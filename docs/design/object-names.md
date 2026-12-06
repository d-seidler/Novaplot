# Graph object names

The pole-figure example plots Intensity against χ and φ. Find pole marks its measured maximum at χ = 30°, φ = 120°. The second graph uses the same columns on Cartesian axes, with a heat map, contour lines and filled contour bands in one layer.

An object path identifies the editable part in both the GUI and MCP. A display label describes its role and quantity using the current worksheet metadata. A plot with a custom legend name keeps that name. When labels collide under one parent, the later items receive the next available number. Existing names with numerical suffixes keep their place. An object in another layer has its own sibling group.

The tables show the expanded, relevant parts. The former inspector grouped field settings under Style. For those paths the previous column gives the part name used in the editor or object API. Style itself opens an alternative editor at the plot's path. The eye and the colour sample are separate from the label. The polar grid and the Cartesian axis settings are separate model objects. The polar drawing uses the axes under `polar`. A pole callout and its marker share one annotation, with the text at its existing child path.

## Pole figure

| Path | Previous name | New name |
|---|---|---|
| `(root)` | Graph: Graph1 | Graph: Graph1 |
| `page` | Page | Page of Graph1 |
| `page/background` | Background | Background |
| `title` | Text: Title | Text: Title |
| `title/font` | Font | Font of Text: Title |
| `layer:0` | Layer 1 | Polar layer 1 |
| `layer:0/background` | Background | Background |
| `layer:0/axes` | Axes | Axes of Layer 1 |
| `layer:0/axes/bottom` | Bottom axis | Angle axis φ |
| `layer:0/axes/bottom/line` | Line | Line of Angle axis φ |
| `layer:0/axes/bottom/major_ticks` | Major ticks | Major ticks of Angle axis φ |
| `layer:0/axes/bottom/minor_ticks` | Minor ticks | Minor ticks of Angle axis φ |
| `layer:0/axes/bottom/labels` | Tick labels | Tick labels of Angle axis φ |
| `layer:0/axes/bottom/labels/font` | Font | Font of Angle axis φ |
| `layer:0/axes/bottom/title` | Axis title | Axis title of Angle axis φ |
| `layer:0/axes/bottom/title/font` | Font | Font of Angle axis φ |
| `layer:0/axes/bottom/grid` | Grid | Grid of Angle axis φ |
| `layer:0/axes/bottom/grid/major` | Major | Major grid lines of Angle axis φ |
| `layer:0/axes/bottom/grid/minor` | Minor | Minor grid lines of Angle axis φ |
| `layer:0/axes/left` | Left axis | Radial axis χ |
| `layer:0/axes/left/line` | Line | Line of Radial axis χ |
| `layer:0/axes/left/major_ticks` | Major ticks | Major ticks of Radial axis χ |
| `layer:0/axes/left/minor_ticks` | Minor ticks | Minor ticks of Radial axis χ |
| `layer:0/axes/left/labels` | Tick labels | Tick labels of Radial axis χ |
| `layer:0/axes/left/labels/font` | Font | Font of Radial axis χ |
| `layer:0/axes/left/title` | Axis title | Axis title of Radial axis χ |
| `layer:0/axes/left/title/font` | Font | Font of Radial axis χ |
| `layer:0/axes/left/grid` | Grid | Grid of Radial axis χ |
| `layer:0/axes/left/grid/major` | Major | Major grid lines of Radial axis χ |
| `layer:0/axes/left/grid/minor` | Minor | Minor grid lines of Radial axis χ |
| `layer:0/axes/top` | Top axis | Angle axis φ (2) |
| `layer:0/axes/top/line` | Line | Line of Angle axis φ |
| `layer:0/axes/top/major_ticks` | Major ticks | Major ticks of Angle axis φ |
| `layer:0/axes/top/minor_ticks` | Minor ticks | Minor ticks of Angle axis φ |
| `layer:0/axes/top/labels` | Tick labels | Tick labels of Angle axis φ |
| `layer:0/axes/top/labels/font` | Font | Font of Angle axis φ |
| `layer:0/axes/top/title` | Axis title | Axis title of Angle axis φ |
| `layer:0/axes/top/title/font` | Font | Font of Angle axis φ |
| `layer:0/axes/top/grid` | Grid | Grid of Angle axis φ |
| `layer:0/axes/top/grid/major` | Major | Major grid lines of Angle axis φ |
| `layer:0/axes/top/grid/minor` | Minor | Minor grid lines of Angle axis φ |
| `layer:0/axes/right` | Right axis | Radial axis χ (2) |
| `layer:0/axes/right/line` | Line | Line of Radial axis χ |
| `layer:0/axes/right/major_ticks` | Major ticks | Major ticks of Radial axis χ |
| `layer:0/axes/right/minor_ticks` | Minor ticks | Minor ticks of Radial axis χ |
| `layer:0/axes/right/labels` | Tick labels | Tick labels of Radial axis χ |
| `layer:0/axes/right/labels/font` | Font | Font of Radial axis χ |
| `layer:0/axes/right/title` | Axis title | Axis title of Radial axis χ |
| `layer:0/axes/right/title/font` | Font | Font of Radial axis χ |
| `layer:0/axes/right/grid` | Grid | Grid of Radial axis χ |
| `layer:0/axes/right/grid/major` | Major | Major grid lines of Radial axis χ |
| `layer:0/axes/right/grid/minor` | Minor | Minor grid lines of Radial axis χ |
| `layer:0/polar` | Polar axes | Polar grid |
| `layer:0/polar/angle` | Angle axis | Angle axis φ |
| `layer:0/polar/angle/line` | Line | Line of Angle axis φ |
| `layer:0/polar/angle/grid` | Grid | Grid of Angle axis φ |
| `layer:0/polar/angle/grid/major` | Major | Major grid lines of Angle axis φ |
| `layer:0/polar/angle/grid/minor` | Minor | Minor grid lines of Angle axis φ |
| `layer:0/polar/angle/major_ticks` | Major ticks | Major ticks of Angle axis φ |
| `layer:0/polar/angle/minor_ticks` | Minor ticks | Minor ticks of Angle axis φ |
| `layer:0/polar/angle/font` | Font | Font of Angle axis φ |
| `layer:0/polar/angle/title` | Axis title | Axis title of Angle axis φ |
| `layer:0/polar/angle/title/font` | Font | Font of Angle axis φ |
| `layer:0/polar/radial` | Radial axis | Radial axis χ |
| `layer:0/polar/radial/line` | Line | Line of Radial axis χ |
| `layer:0/polar/radial/grid` | Grid | Grid of Radial axis χ |
| `layer:0/polar/radial/grid/major` | Major | Major grid lines of Radial axis χ |
| `layer:0/polar/radial/grid/minor` | Minor | Minor grid lines of Radial axis χ |
| `layer:0/polar/radial/major_ticks` | Major ticks | Major ticks of Radial axis χ |
| `layer:0/polar/radial/minor_ticks` | Minor ticks | Minor ticks of Radial axis χ |
| `layer:0/polar/radial/font` | Font | Font of Radial axis χ |
| `layer:0/polar/radial/title` | Axis title | Axis title of Radial axis χ |
| `layer:0/polar/radial/title/font` | Font | Font of Radial axis χ |
| `layer:0/legend` | Legend | Legend of Layer 1 |
| `layer:0/legend/frame` | Frame | Frame |
| `layer:0/legend/background` | Background | Background |
| `layer:0/legend/font` | Font | Font of Legend |
| `layer:0/plot:0` | Plot: B | Intensity map (χ, φ) |
| `layer:0/plot:0/modifiers` | Modifiers | Colour scale of Intensity |
| `layer:0/plot:0/modifiers/color_bar` | Colour bar | Colour bar · Intensity |
| `layer:0/plot:0/modifiers/color_bar/frame` | Frame | Frame of Intensity |
| `layer:0/plot:0/modifiers/color_bar/font` | Font | Font of Intensity |
| `layer:0/plot:0/contour` | Contour | Contour lines of Intensity |
| `layer:0/plot:0/contour/line` | Line | Contour stroke of Intensity |
| `layer:0/plot:0/contour/label_font` | Label font | Label font of Intensity |
| `layer:0/plot:0/pole` | Pole figure | Polar projection of Intensity |
| `shape:0` | Callout: Pole χ = 30.00°, φ = 120… | Pole marker χ = 30°, φ = 120° |
| `shape:0/start` | Point (Data: 120, 30) | Point (Data: 120, 30) of pole marker |
| `shape:0/end` | Point (Offset from start (pt): -12, -20.78) | Point (Offset from start (pt): -12, -20.78) of pole marker |
| `shape:0/text` | Annotation text | Pole callout χ = 30°, φ = 120° |
| `shape:0/text/font` | Font | Font of pole marker |
| `shape:0/text/background` | Background | Background of pole marker |
| `shape:0/text/frame` | Frame | Frame of pole marker |
| `shape:0/line` | Line | Line of pole marker |
| `shape:0/fill` | Fill | Fill of pole marker |

## Heat map with contour lines and filled bands

| Path | Previous name | New name |
|---|---|---|
| `(root)` | Graph: Graph1 | Graph: Graph1 |
| `page` | Page | Page of Graph1 |
| `page/background` | Background | Background |
| `title` | Text: Title | Text: Title |
| `title/font` | Font | Font of Text: Title |
| `layer:0` | Layer 1 | Layer 1 |
| `layer:0/background` | Background | Background |
| `layer:0/axes` | Axes | Axes of Layer 1 |
| `layer:0/axes/bottom` | Bottom axis | Bottom axis |
| `layer:0/axes/bottom/line` | Line | Line of Bottom axis |
| `layer:0/axes/bottom/major_ticks` | Major ticks | Major ticks |
| `layer:0/axes/bottom/minor_ticks` | Minor ticks | Minor ticks |
| `layer:0/axes/bottom/labels` | Tick labels | Tick labels of Bottom axis |
| `layer:0/axes/bottom/labels/font` | Font | Font of Tick labels |
| `layer:0/axes/bottom/title` | Axis title | Axis title of Bottom axis |
| `layer:0/axes/bottom/title/font` | Font | Font of Axis title |
| `layer:0/axes/bottom/grid` | Grid | Grid of Bottom axis |
| `layer:0/axes/bottom/grid/major` | Major | Major |
| `layer:0/axes/bottom/grid/minor` | Minor | Minor |
| `layer:0/axes/left` | Left axis | Left axis |
| `layer:0/axes/left/line` | Line | Line of Left axis |
| `layer:0/axes/left/major_ticks` | Major ticks | Major ticks |
| `layer:0/axes/left/minor_ticks` | Minor ticks | Minor ticks |
| `layer:0/axes/left/labels` | Tick labels | Tick labels of Left axis |
| `layer:0/axes/left/labels/font` | Font | Font of Tick labels |
| `layer:0/axes/left/title` | Axis title | Axis title of Left axis |
| `layer:0/axes/left/title/font` | Font | Font of Axis title |
| `layer:0/axes/left/grid` | Grid | Grid of Left axis |
| `layer:0/axes/left/grid/major` | Major | Major |
| `layer:0/axes/left/grid/minor` | Minor | Minor |
| `layer:0/axes/top` | Top axis | Top axis |
| `layer:0/axes/top/line` | Line | Line of Top axis |
| `layer:0/axes/top/major_ticks` | Major ticks | Major ticks |
| `layer:0/axes/top/minor_ticks` | Minor ticks | Minor ticks |
| `layer:0/axes/top/labels` | Tick labels | Tick labels of Top axis |
| `layer:0/axes/top/labels/font` | Font | Font of Tick labels |
| `layer:0/axes/top/title` | Axis title | Axis title of Top axis |
| `layer:0/axes/top/title/font` | Font | Font of Axis title |
| `layer:0/axes/top/grid` | Grid | Grid of Top axis |
| `layer:0/axes/top/grid/major` | Major | Major |
| `layer:0/axes/top/grid/minor` | Minor | Minor |
| `layer:0/axes/right` | Right axis | Right axis |
| `layer:0/axes/right/line` | Line | Line of Right axis |
| `layer:0/axes/right/major_ticks` | Major ticks | Major ticks |
| `layer:0/axes/right/minor_ticks` | Minor ticks | Minor ticks |
| `layer:0/axes/right/labels` | Tick labels | Tick labels of Right axis |
| `layer:0/axes/right/labels/font` | Font | Font of Tick labels |
| `layer:0/axes/right/title` | Axis title | Axis title of Right axis |
| `layer:0/axes/right/title/font` | Font | Font of Axis title |
| `layer:0/axes/right/grid` | Grid | Grid of Right axis |
| `layer:0/axes/right/grid/major` | Major | Major |
| `layer:0/axes/right/grid/minor` | Minor | Minor |
| `layer:0/legend` | Legend | Legend of Layer 1 |
| `layer:0/legend/frame` | Frame | Frame |
| `layer:0/legend/background` | Background | Background |
| `layer:0/legend/font` | Font | Font of Legend |
| `layer:0/plot:0` | Plot: B | Heat map · Intensity |
| `layer:0/plot:0/modifiers` | Modifiers | Colour scale of Intensity |
| `layer:0/plot:0/modifiers/color_bar` | Colour bar | Colour bar · Intensity |
| `layer:0/plot:0/modifiers/color_bar/frame` | Frame | Frame of Intensity |
| `layer:0/plot:0/modifiers/color_bar/font` | Font | Font of Intensity |
| `layer:0/plot:0/contour` | Contour | Contour lines of Intensity |
| `layer:0/plot:0/contour/line` | Line | Contour stroke of Intensity |
| `layer:0/plot:0/contour/label_font` | Label font | Label font of Intensity |
| `layer:0/plot:0/image` | Image | Image of Intensity |
| `layer:0/plot:1` | Plot: B | Contour lines of Intensity |
| `layer:0/plot:1/line` | Line | Line of Intensity |
| `layer:0/plot:1/modifiers` | Modifiers | Colour scale of Intensity |
| `layer:0/plot:1/modifiers/color_bar` | Colour bar | Colour bar · Intensity |
| `layer:0/plot:1/modifiers/color_bar/frame` | Frame | Frame of Intensity |
| `layer:0/plot:1/modifiers/color_bar/font` | Font | Font of Intensity |
| `layer:0/plot:1/contour` | Contour | Contour levels of Intensity |
| `layer:0/plot:1/contour/line` | Line | Contour stroke of Intensity |
| `layer:0/plot:1/contour/label_font` | Label font | Label font of Intensity |
| `layer:0/plot:2` | Plot: B | Contour fill of Intensity |
| `layer:0/plot:2/line` | Line | Line of Intensity |
| `layer:0/plot:2/modifiers` | Modifiers | Colour scale of Intensity |
| `layer:0/plot:2/modifiers/color_bar` | Colour bar | Colour bar · Intensity |
| `layer:0/plot:2/modifiers/color_bar/frame` | Frame | Frame of Intensity |
| `layer:0/plot:2/modifiers/color_bar/font` | Font | Font of Intensity |
| `layer:0/plot:2/contour` | Contour | Contour levels of Intensity |
| `layer:0/plot:2/contour/line` | Line | Contour stroke of Intensity |
| `layer:0/plot:2/contour/label_font` | Label font | Label font of Intensity |
