/**
 * File › Export… is the editor frame's export dialog over the engine's `file.export` (KitCommon
 * 1.0, CM-F): the frame asks the engine for the bytes and the host writes them as a new file beside
 * the document. What the kit gives the dialog is here: its scopes (the whole document and a range
 * of pages for PDF, the current page for both), the parameters each scope adds, and the new file's
 * name.
 */

export type ExportFormat = 'pdf' | 'png'

/**
 * The engine's `file.export` parameters for a format and the current page (from 1): the whole
 * document as PDF, the current page as PNG.
 */
export function exportParams(format: ExportFormat, page: number): Record<string, unknown> {
  return format === 'png' ? { format, pages: String(Math.max(1, Math.floor(page) || 1)) } : { format }
}

/**
 * The new file's name without its extension: the document's, and for one page of a document of
 * several pages, which page.
 */
export function exportBaseName(documentPath: string, documentName: string, page: number | null = null): string {
  const own = documentName || documentPath.slice(documentPath.lastIndexOf('/') + 1)
  const stem = own.replace(/\.[^.]+$/, '').replace(/[\\/:*?"<>|]/g, '_').trim() || 'Document'
  return page == null ? stem : `${stem} - ${page}`
}

/**
 * The new file's workspace path: in the document's folder, named after the document; a page of a
 * document of several pages says which.
 */
export function exportPath(documentPath: string, documentName: string, extension: string, page: number | null = null): string {
  const folder = documentPath.includes('/') ? documentPath.slice(0, documentPath.lastIndexOf('/') + 1) : ''
  return `${folder}${exportBaseName(documentPath, documentName, page)}.${extension}`
}

/** The export dialog's scopes, by id: `all` (PDF only), `current` and `range` (PDF only). */
export type ExportScopeId = 'all' | 'current' | 'range'

/** Which formats each scope is offered for: a PNG is one page, so only the current page. */
export const SCOPE_FORMATS: Readonly<Record<ExportScopeId, readonly ExportFormat[]>> = { all: ['pdf'], current: ['pdf', 'png'], range: ['pdf'] }

/** What a scope adds to `file.export`: the current page (from 1) names its page; the range its own `pages`. */
export function scopeParams(scope: ExportScopeId, page: number): Record<string, unknown> {
  return scope === 'current' ? { pages: String(Math.max(1, Math.floor(page) || 1)) } : {}
}

/**
 * The name of the file a scope writes: one page of a document of several pages says which; the
 * whole document and a range are named after the document.
 */
export function scopeBaseName(scope: string | undefined, documentPath: string, documentName: string, page: number, pages: number): string {
  const numbered = scope === 'current' && pages > 1 ? Math.max(1, Math.floor(page) || 1) : null
  return exportBaseName(documentPath, documentName, numbered)
}
