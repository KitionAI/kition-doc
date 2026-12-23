/**
 * The font files the editor gives the engine, in this order. `scripts/build-engine.sh` copies them
 * from kition-fonts into the package's `fonts/`: the web build of the engine embeds no CJK face.
 */

/**
 * Before a document opens: Chinese, and the metric-compatible stand-ins for Office's fonts
 * (decision F1).
 */
export const FONTS = [
  'DroidSansFallbackFull.ttf',
  'Carlito-Regular.ttf',
  'Carlito-Bold.ttf',
  'Carlito-Italic.ttf',
  'Carlito-BoldItalic.ttf',
  'Caladea-Regular.ttf',
  'Caladea-Bold.ttf',
  'Caladea-Italic.ttf',
  'Caladea-BoldItalic.ttf',
  'Arimo-Variable.ttf',
  'Arimo-Italic-Variable.ttf',
  'Tinos-Regular.ttf',
  'Tinos-Bold.ttf',
  'Tinos-Italic.ttf',
  'Cousine-Regular.ttf',
]

/**
 * Once a document has Korean text the faces above cannot draw (the engine's `wantsFonts`). It
 * lays the document out again, so a document without any never loads it.
 */
export const LAZY_FONTS = ['NanumGothic-Regular.ttf']
