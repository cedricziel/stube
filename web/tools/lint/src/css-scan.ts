import postcss from "postcss";

/** A match inside scanned CSS: its offset from the start of the scanned text and the matched text. */
export interface Finding {
  readonly offset: number;
  readonly text: string;
}

// CSS Color 4 named colours; `transparent` and `currentColor` are keywords, not literals.
const NAMED_COLOURS = new Set(
  (
    "aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue blueviolet brown " +
    "burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson cyan darkblue darkcyan " +
    "darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta darkolivegreen darkorange darkorchid " +
    "darkred darksalmon darkseagreen darkslateblue darkslategray darkslategrey darkturquoise darkviolet " +
    "deeppink deepskyblue dimgray dimgrey dodgerblue firebrick floralwhite forestgreen fuchsia gainsboro " +
    "ghostwhite gold goldenrod gray green greenyellow grey honeydew hotpink indianred indigo ivory khaki " +
    "lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral lightcyan lightgoldenrodyellow " +
    "lightgray lightgreen lightgrey lightpink lightsalmon lightseagreen lightskyblue lightslategray " +
    "lightslategrey lightsteelblue lightyellow lime limegreen linen magenta maroon mediumaquamarine " +
    "mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue mediumspringgreen mediumturquoise " +
    "mediumvioletred midnightblue mintcream mistyrose moccasin navajowhite navy oldlace olive olivedrab " +
    "orange orangered orchid palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff peru " +
    "pink plum powderblue purple rebeccapurple red rosybrown royalblue saddlebrown salmon sandybrown " +
    "seagreen seashell sienna silver skyblue slateblue slategray slategrey snow springgreen steelblue tan " +
    "teal thistle tomato turquoise violet wheat white whitesmoke yellow yellowgreen"
  ).split(" "),
);

const LITERAL =
  /#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\(|-?[a-z_][\w-]*/gi;

// Properties whose identifiers are names (fonts, animations, grid areas), never colours.
const NAME_PROPERTIES =
  /^(?:font(?:-family)?|animation(?:-name)?|grid(?:-area|-template-areas|-template|-row|-column|-row-start|-row-end|-column-start|-column-end)?|container(?:-name)?|view-transition-name|counter-(?:reset|increment|set)|list-style(?:-type)?|transition(?:-property)?|will-change)$/i;

// Masks comments, custom-property names, strings and url() so their contents are not read as colours.
const MASKED =
  /\/\*[\s\S]*?\*\/|--[\w-]+|"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|\burl\([^)]*\)/gi;

/** Finds literal colours in one declaration value. */
function literalColoursInValue(prop: string, value: string): Finding[] {
  const masked = value.replace(MASKED, (m) => " ".repeat(m.length));
  const findings: Finding[] = [];
  for (const match of masked.matchAll(LITERAL)) {
    const text = match[0];
    const isName = !text.startsWith("#") && !text.endsWith("(");
    if (
      isName &&
      (NAME_PROPERTIES.test(prop) || !NAMED_COLOURS.has(text.toLowerCase()))
    ) {
      continue;
    }
    findings.push({ offset: match.index, text });
  }
  return findings;
}

interface Declaration {
  readonly prop: string;
  readonly propOffset: number;
  readonly value: string;
  readonly valueOffset: number;
}

/** Lists the declarations of a stylesheet, or of a `style` attribute when `inline` is set. */
function declarations(css: string, inline: boolean): Declaration[] {
  const wrapped = inline ? `x{${css}}` : css;
  const shift = inline ? 2 : 0;
  let root: postcss.Root;
  try {
    root = postcss.parse(wrapped);
  } catch {
    return []; // Syntax errors are the compiler's to report.
  }
  const result: Declaration[] = [];
  root.walkDecls((decl) => {
    const start = decl.source?.start?.offset;
    if (start === undefined) return;
    const between = decl.raws.between ?? ":";
    const raw =
      (decl.raws as { value?: { raw: string } }).value?.raw ?? decl.value;
    result.push({
      prop: decl.prop,
      propOffset: start - shift,
      value: raw,
      valueOffset: start + decl.prop.length + between.length - shift,
    });
  });
  return result;
}

/** Finds literal colours in a stylesheet (or `style` attribute text when `inline` is set). */
export function literalColours(css: string, inline = false): Finding[] {
  return declarations(css, inline).flatMap((decl) =>
    literalColoursInValue(decl.prop, decl.value).map((f) => ({
      offset: decl.valueOffset + f.offset,
      text: f.text,
    })),
  );
}

const GLOW = /--glow[\w-]*/g;

/** Finds declarations and references of `--glow*` custom properties. */
export function glowReferences(css: string, inline = false): Finding[] {
  return declarations(css, inline).flatMap((decl) => {
    const found: Finding[] = [];
    if (decl.prop.startsWith("--glow"))
      found.push({ offset: decl.propOffset, text: decl.prop });
    const value = decl.value.replace(/\/\*[\s\S]*?\*\//g, (c) =>
      " ".repeat(c.length),
    );
    for (const m of value.matchAll(GLOW)) {
      found.push({ offset: decl.valueOffset + m.index, text: m[0] });
    }
    return found;
  });
}
