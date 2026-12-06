//! Conversion between columns and Apache Arrow arrays (feature `arrow`).
//!
//! | Column type | Arrow type written | Arrow types read |
//! |---|---|---|
//! | `F64` | `Float64` | `Float64`, `Float32`, `Float16` |
//! | `I64` | `Int64` | all integer types, `Boolean` (0/1) |
//! | `Text` | `Utf8` | `Utf8`, `LargeUtf8`, `Utf8View` |
//! | `DateTime` | `Timestamp(ns, tz)` | `Timestamp(any unit, tz)`, `Date32`, `Date64` |
//! | `Categorical` | `Dictionary(UInt32, Utf8)` | `Dictionary(any integer, Utf8/LargeUtf8)` |
//! | `Complex` | `Struct{re: Float64, im: Float64}` | the same |
//!
//! Missing values become Arrow nulls and vice versa. Data is copied, because column storage
//! is chunked and Arrow buffers are contiguous.

use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::types::{
    ArrowDictionaryKeyType, ArrowPrimitiveType, Date32Type, Date64Type, Float16Type, Float32Type,
    Float64Type, Int8Type, Int16Type, Int32Type, Int64Type, TimestampMicrosecondType,
    TimestampMillisecondType, TimestampNanosecondType, TimestampSecondType, UInt8Type, UInt16Type,
    UInt32Type, UInt64Type,
};
use arrow_array::{
    Array, ArrayRef, DictionaryArray, Float64Array, Int64Array, StringArray, StructArray,
    TimestampNanosecondArray, UInt32Array,
};
use arrow_buffer::{ArrowNativeType, NullBuffer};
use arrow_schema::{DataType as ArrowType, Field, Fields, TimeUnit};

use crate::intern::interned_text;
use crate::{Chunked, Column, ColumnData, ColumnMeta, Complex64, DataError, DataType};

const NS_PER_DAY: i64 = 86_400_000_000_000;

impl Column {
    /// Converts the column to an Arrow array.
    pub fn to_arrow(&self) -> ArrayRef {
        let valid = |i: usize| !self.is_missing(i);
        match self.data() {
            ColumnData::F64(c) => Arc::new(
                c.iter()
                    .map(|&v| (!v.is_nan()).then_some(v))
                    .collect::<Float64Array>(),
            ),
            ColumnData::I64(c) => Arc::new(
                c.iter()
                    .enumerate()
                    .map(|(i, &v)| valid(i).then_some(v))
                    .collect::<Int64Array>(),
            ),
            ColumnData::Text(c) => Arc::new(
                c.iter()
                    .enumerate()
                    .map(|(i, s)| valid(i).then_some(s.as_ref()))
                    .collect::<StringArray>(),
            ),
            ColumnData::DateTime(c) => Arc::new(
                c.iter()
                    .enumerate()
                    .map(|(i, &v)| valid(i).then_some(v))
                    .collect::<TimestampNanosecondArray>()
                    .with_timezone_opt(self.meta.timezone.clone()),
            ),
            ColumnData::Categorical { codes, categories } => {
                let keys: UInt32Array = codes
                    .iter()
                    .enumerate()
                    .map(|(i, &k)| valid(i).then_some(k))
                    .collect();
                let values = StringArray::from_iter_values(categories.iter().map(|s| s.as_ref()));
                Arc::new(
                    DictionaryArray::<UInt32Type>::try_new(keys, Arc::new(values))
                        .expect("category codes are always in range"),
                )
            }
            ColumnData::Complex(c) => {
                let re: Float64Array = c.iter().map(|z| z.re).collect::<Vec<_>>().into();
                let im: Float64Array = c.iter().map(|z| z.im).collect::<Vec<_>>().into();
                let nulls = NullBuffer::from((0..c.len()).map(valid).collect::<Vec<_>>());
                Arc::new(
                    StructArray::try_new(
                        complex_fields(),
                        vec![Arc::new(re), Arc::new(im)],
                        Some(nulls),
                    )
                    .expect("complex struct layout is valid"),
                )
            }
        }
    }

    /// Creates a column from an Arrow array. See the module docs for supported types.
    ///
    /// `meta` is used as given, except that a timestamp's time zone is stored in
    /// [`ColumnMeta::timezone`].
    pub fn from_arrow(array: &dyn Array, mut meta: ColumnMeta) -> Result<Column, DataError> {
        let col = match array.data_type() {
            ArrowType::Float64 => floats::<Float64Type>(array, |v| v),
            ArrowType::Float32 => floats::<Float32Type>(array, f64::from),
            ArrowType::Float16 => floats::<Float16Type>(array, f64::from),
            ArrowType::Int8 => ints::<Int8Type>(array)?,
            ArrowType::Int16 => ints::<Int16Type>(array)?,
            ArrowType::Int32 => ints::<Int32Type>(array)?,
            ArrowType::Int64 => ints::<Int64Type>(array)?,
            ArrowType::UInt8 => ints::<UInt8Type>(array)?,
            ArrowType::UInt16 => ints::<UInt16Type>(array)?,
            ArrowType::UInt32 => ints::<UInt32Type>(array)?,
            ArrowType::UInt64 => ints::<UInt64Type>(array)?,
            ArrowType::Boolean => {
                let a = array.as_boolean();
                let values = a.iter().map(|v| i64::from(v.unwrap_or(false))).collect();
                Column::from_parts(ColumnData::I64(Chunked::from_vec(values)), validity(a))
            }
            ArrowType::Utf8 => text(array.as_string::<i32>(), |a, i| a.value(i)),
            ArrowType::LargeUtf8 => text(array.as_string::<i64>(), |a, i| a.value(i)),
            ArrowType::Utf8View => text(array.as_string_view(), |a, i| a.value(i)),
            ArrowType::Timestamp(unit, tz) => {
                meta.timezone = tz.as_deref().map(str::to_owned);
                match unit {
                    TimeUnit::Second => times::<TimestampSecondType>(array, 1_000_000_000)?,
                    TimeUnit::Millisecond => times::<TimestampMillisecondType>(array, 1_000_000)?,
                    TimeUnit::Microsecond => times::<TimestampMicrosecondType>(array, 1_000)?,
                    TimeUnit::Nanosecond => times::<TimestampNanosecondType>(array, 1)?,
                }
            }
            ArrowType::Date32 => {
                let a = array.as_primitive::<Date32Type>();
                let values = a
                    .values()
                    .iter()
                    .map(|&d| i64::from(d) * NS_PER_DAY)
                    .collect();
                Column::from_parts(ColumnData::DateTime(Chunked::from_vec(values)), validity(a))
            }
            ArrowType::Date64 => times::<Date64Type>(array, 1_000_000)?,
            ArrowType::Dictionary(key, value)
                if matches!(**value, ArrowType::Utf8 | ArrowType::LargeUtf8) =>
            {
                match **key {
                    ArrowType::Int8 => dictionary::<Int8Type>(array)?,
                    ArrowType::Int16 => dictionary::<Int16Type>(array)?,
                    ArrowType::Int32 => dictionary::<Int32Type>(array)?,
                    ArrowType::Int64 => dictionary::<Int64Type>(array)?,
                    ArrowType::UInt8 => dictionary::<UInt8Type>(array)?,
                    ArrowType::UInt16 => dictionary::<UInt16Type>(array)?,
                    ArrowType::UInt32 => dictionary::<UInt32Type>(array)?,
                    ArrowType::UInt64 => dictionary::<UInt64Type>(array)?,
                    _ => return Err(unsupported(array)),
                }
            }
            ArrowType::Struct(fields) if *fields == complex_fields() => {
                let s = array.as_struct();
                let re = s.column(0).as_primitive::<Float64Type>();
                let im = s.column(1).as_primitive::<Float64Type>();
                let values = (0..s.len())
                    .map(|i| {
                        if s.is_null(i) || re.is_null(i) || im.is_null(i) {
                            Complex64::new(f64::NAN, f64::NAN)
                        } else {
                            Complex64::new(re.value(i), im.value(i))
                        }
                    })
                    .collect::<Vec<_>>();
                Column::from_complex(values)
            }
            _ => return Err(unsupported(array)),
        };
        Ok(col.with_meta(meta))
    }
}

/// The field layout used for complex columns.
fn complex_fields() -> Fields {
    Fields::from(vec![
        Field::new("re", ArrowType::Float64, true),
        Field::new("im", ArrowType::Float64, true),
    ])
}

fn unsupported(array: &dyn Array) -> DataError {
    DataError::UnsupportedArrowType(array.data_type().to_string())
}

/// Validity vector of an array (`None` if it has no nulls).
fn validity(array: &dyn Array) -> Option<Vec<bool>> {
    array.logical_nulls().map(|n| n.iter().collect())
}

fn floats<T: ArrowPrimitiveType>(array: &dyn Array, to_f64: impl Fn(T::Native) -> f64) -> Column {
    let a = array.as_primitive::<T>();
    Column::from_f64(
        a.iter()
            .map(|v| v.map_or(f64::NAN, &to_f64))
            .collect::<Vec<_>>(),
    )
}

fn ints<T>(array: &dyn Array) -> Result<Column, DataError>
where
    T: ArrowPrimitiveType,
    T::Native: TryInto<i64> + ToString,
{
    let a = array.as_primitive::<T>();
    let values = a
        .values()
        .iter()
        .enumerate()
        .map(|(row, &v)| {
            if a.is_null(row) {
                return Ok(0);
            }
            v.try_into().map_err(|_| DataError::Conversion {
                row,
                value: v.to_string(),
                target: DataType::I64,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Column::from_parts(
        ColumnData::I64(Chunked::from_vec(values)),
        validity(a),
    ))
}

/// Timestamps of any unit, scaled to nanoseconds.
fn times<T>(array: &dyn Array, ns_per_unit: i64) -> Result<Column, DataError>
where
    T: ArrowPrimitiveType<Native = i64>,
{
    let a = array.as_primitive::<T>();
    let values = a
        .values()
        .iter()
        .enumerate()
        .map(|(row, &v)| {
            if a.is_null(row) {
                return Ok(0);
            }
            v.checked_mul(ns_per_unit)
                .ok_or_else(|| DataError::Conversion {
                    row,
                    value: v.to_string(),
                    target: DataType::DateTime,
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Column::from_parts(
        ColumnData::DateTime(Chunked::from_vec(values)),
        validity(a),
    ))
}

/// A text column from a string array, `value(array, i)` being the i-th string; nulls are
/// missing (stored as empty strings). Repeated values share one allocation.
fn text<A: Array + Sync>(array: &A, value: impl Fn(&A, usize) -> &str + Sync) -> Column {
    let values = interned_text(array.len(), |i| {
        if array.is_null(i) {
            ""
        } else {
            value(array, i)
        }
    });
    Column::from_parts(ColumnData::Text(values), validity(array))
}

/// String values of a string-typed array, `None` for nulls.
fn string_values(array: &dyn Array) -> Option<Vec<Option<Arc<str>>>> {
    Some(match array.data_type() {
        ArrowType::Utf8 => array
            .as_string::<i32>()
            .iter()
            .map(|s| s.map(Arc::from))
            .collect(),
        ArrowType::LargeUtf8 => array
            .as_string::<i64>()
            .iter()
            .map(|s| s.map(Arc::from))
            .collect(),
        ArrowType::Utf8View => array
            .as_string_view()
            .iter()
            .map(|s| s.map(Arc::from))
            .collect(),
        _ => return None,
    })
}

fn dictionary<K: ArrowDictionaryKeyType>(array: &dyn Array) -> Result<Column, DataError> {
    let d = array.as_dictionary::<K>();
    let labels = string_values(d.values().as_ref()).ok_or_else(|| unsupported(array))?;
    let categories: Vec<Arc<str>> = labels
        .into_iter()
        .map(|s| s.unwrap_or_else(|| "".into()))
        .collect();
    let mut valid = Vec::with_capacity(d.len());
    let codes = d
        .keys()
        .iter()
        .map(|k| {
            let code = k
                .and_then(|k| k.to_usize())
                .and_then(|k| u32::try_from(k).ok());
            valid.push(code.is_some());
            code.unwrap_or(0)
        })
        .collect();
    Ok(Column::from_parts(
        ColumnData::Categorical {
            codes,
            categories: Arc::new(categories),
        },
        Some(valid),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;
    use arrow_array::{BooleanArray, Int8Array, LargeStringArray, TimestampMillisecondArray};

    fn roundtrip(col: &Column) -> Column {
        Column::from_arrow(col.to_arrow().as_ref(), col.meta.clone()).unwrap()
    }

    #[test]
    fn roundtrip_every_type_with_missing() {
        let mut cols = vec![
            Column::from_f64(vec![1.0, f64::NAN, 3.0]),
            Column::from_i64(vec![1, 2, 3]),
            Column::from_text(["a", "b", "c"]),
            Column::from_datetime_ns(vec![0, 1, -5]),
            Column::from_categories(["x", "y", "x"]),
            Column::from_complex(vec![
                Complex64::new(1.0, 2.0),
                Complex64::new(3.0, -4.0),
                Complex64::new(0.0, 0.0),
            ]),
        ];
        for c in &mut cols {
            c.set(1, Value::Missing).unwrap();
            c.meta.short_name = "A".into();
        }
        cols[3].meta.timezone = Some("Europe/Berlin".into());
        for c in &cols {
            let back = roundtrip(c);
            assert_eq!(&back, c, "{}", c.data_type());
            assert!(back.is_missing(1));
        }
    }

    /// Large text columns (several chunks, built in parallel, repeated values shared) read
    /// back exactly from every string type: empty strings, non-ASCII text, nulls.
    #[test]
    fn large_text_roundtrip() {
        use arrow_array::StringViewArray;
        let labels = ["", "α", "日本語", "x", "🎉 emoji", ""];
        let values: Vec<String> = (0..200_000)
            .map(|i| match i % 3 {
                0 => format!("distinct-ü{i}"),
                _ => labels[i % labels.len()].to_owned(),
            })
            .collect();
        let mut col = Column::from_text(values.iter().map(String::as_str));
        for i in [0, 5, 65_536, 199_999] {
            col.set(i, Value::Missing).unwrap();
        }
        assert_eq!(roundtrip(&col), col);
        let opt = |i: usize| (!col.is_missing(i)).then(|| values[i].as_str());
        let large: LargeStringArray = (0..values.len()).map(opt).collect();
        let view: StringViewArray = (0..values.len()).map(opt).collect();
        for array in [&large as &dyn Array, &view] {
            let back = Column::from_arrow(array, ColumnMeta::default()).unwrap();
            assert_eq!(back, col, "{}", array.data_type());
        }
        let back = roundtrip(&col);
        assert_eq!(back.get(1).unwrap(), Value::text("α"));
        assert_eq!(back.get(2).unwrap(), Value::text("日本語"));
        assert_eq!(back.get(11).unwrap(), Value::text(""));
        assert_eq!(back.get(6).unwrap(), Value::text("distinct-ü6"));
        assert!(back.is_missing(65_536));
    }

    #[test]
    fn writes_expected_arrow_types() {
        let tz = Column::from_datetime_ns(vec![0]).with_meta(ColumnMeta {
            timezone: Some("UTC".into()),
            ..Default::default()
        });
        assert_eq!(
            tz.to_arrow().data_type(),
            &ArrowType::Timestamp(TimeUnit::Nanosecond, Some("UTC".into()))
        );
        assert_eq!(
            Column::from_categories(["a"]).to_arrow().data_type(),
            &ArrowType::Dictionary(Box::new(ArrowType::UInt32), Box::new(ArrowType::Utf8))
        );
    }

    #[test]
    fn reads_other_arrow_types() {
        let m = ColumnMeta::default;
        let c = Column::from_arrow(&Int8Array::from(vec![Some(1), None]), m()).unwrap();
        assert_eq!(c.data_type(), DataType::I64);
        assert!(c.is_missing(1));

        let c = Column::from_arrow(&BooleanArray::from(vec![true, false]), m()).unwrap();
        assert_eq!(c.values(), vec![Value::I64(1), Value::I64(0)]);

        let c = Column::from_arrow(&LargeStringArray::from(vec!["q"]), m()).unwrap();
        assert_eq!(c.get(0).unwrap(), Value::text("q"));

        let ts = TimestampMillisecondArray::from(vec![1500]).with_timezone("UTC");
        let c = Column::from_arrow(&ts, m()).unwrap();
        assert_eq!(c.get(0).unwrap(), Value::DateTime(1_500_000_000));
        assert_eq!(c.meta.timezone.as_deref(), Some("UTC"));

        let big = arrow_array::UInt64Array::from(vec![u64::MAX]);
        assert!(matches!(
            Column::from_arrow(&big, m()),
            Err(DataError::Conversion { row: 0, .. })
        ));

        let list = arrow_array::ListArray::new_null(
            Arc::new(Field::new("item", ArrowType::Int32, true)),
            1,
        );
        assert!(matches!(
            Column::from_arrow(&list, m()),
            Err(DataError::UnsupportedArrowType(_))
        ));
    }
}
