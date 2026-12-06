# Analysis output audit, December 2026

The session audit dispatches every registered `stats.*` operation on a fresh worksheet.
The fixture has 24 matched observations, three measured variables in mV, two crossed
factors, binary responses and event times in hours. Each case checks a named numeric
result with its expected unit. A new statistics operation requires an audit case.

| Outputs | Checks |
|---|---|
| Descriptive, t, z, variance and rank tests | Sample summaries, location estimates and intervals use the sample unit. Variances use its square. Ratios, ranks and p-values are dimensionless. |
| Counts, proportions, rates, cross-tabs, normality and outliers | Count and category inputs, named report columns, finite test results and p-value range. |
| One-way, factorial and repeated ANOVA | Indexed factors and paired conditions, squared units for sums and mean squares, measurement units for differences. |
| Correlation, PCA, clustering and LDA | Dimensionless correlations, covariance eigenvalues, centroid coordinates, merge heights and classification summaries. Columns spanning incompatible units have no shared unit. |
| ROC and survival | Score thresholds follow the score unit. Survival times, medians and their limits follow the time unit. Probabilities remain dimensionless. |
| Report display and MCP | Numeric cells retain precision. The worksheet and conclusions use automatic number formatting. MCP exposes the estimate's unit and input through `get_properties`. |
| Multi-peak fit | Nine fitted peaks, the source and the total have distinct colour and dash combinations. |
| Inspector | Click a stats, signal or peaks sheet tab, the derivative's result link, or a fitted curve in the graph. Refit reopens the source curve with its original starts, constraints and X range. |
