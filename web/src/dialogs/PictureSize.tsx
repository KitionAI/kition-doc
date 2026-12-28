import { useEffect, useState } from 'react'
import { Checkbox, TextInput, useKitEditor } from '@kition/base/editor'
import { DialogShell, Row, numberOf, shown } from './Shell'
import type { DocInfo } from '../doc'

/**
 * Size (Picture Format › Size): the selected picture's (or shape's) width and height in points, the
 * aspect ratio locked by default, and a picture's angle. It starts from the object's size (the
 * Selection Pane's list, matched with the selection) and the picture's angle (`inspect().picture`);
 * OK runs one `image.size` when the size changed and one `arrange.rotation` when the angle did
 * (both changed: two undo steps).
 */
type Listed = { pos?: { path?: number[]; off?: number }; width?: number; height?: number }
type Ends = { anchor?: { path?: number[]; off?: number }; focus?: { path?: number[]; off?: number } }

const same = (a?: { path?: number[]; off?: number }, b?: { path?: number[]; off?: number }) => !!a && !!b && a.off === b.off && JSON.stringify(a.path) === JSON.stringify(b.path)

export function PictureSize() {
  const { run, query, t, session } = useKitEditor()
  // A picture's angle (a shape turns by its handle and Shape Format).
  const turned = (session.state as DocInfo | null)?.picture?.rotation ?? null
  const [rotation, setRotation] = useState(() => (turned == null ? '' : shown(turned, 1)))
  const [size, setSize] = useState<[number, number] | null>(null)
  const [width, setWidth] = useState('')
  const [height, setHeight] = useState('')
  const [lock, setLock] = useState(true)
  useEffect(() => {
    let stale = false
    void (async () => {
      const ends = await query<Ends>('file.selection')
      const objects = (await query<Listed[]>('arrange.selectionPane')) ?? []
      if (stale) return
      const found = objects.find((object) => same(object.pos, ends?.anchor) || same(object.pos, ends?.focus))
      const now: [number, number] | null = found?.width != null && found.height != null ? [found.width, found.height] : null
      setSize(now)
      setWidth(shown(now?.[0] ?? null, 1))
      setHeight(shown(now?.[1] ?? null, 1))
    })()
    return () => {
      stale = true
    }
  }, [query])
  const typeWidth = (text: string) => {
    setWidth(text)
    const value = numberOf(text)
    if (lock && size && value != null && size[0] > 0) setHeight(shown((value * size[1]) / size[0], 1))
  }
  const typeHeight = (text: string) => {
    setHeight(text)
    const value = numberOf(text)
    if (lock && size && value != null && size[1] > 0) setWidth(shown((value * size[0]) / size[1], 1))
  }
  const w = numberOf(width)
  const h = numberOf(height)
  const degrees = turned == null ? null : numberOf(rotation)
  const bad = w == null || h == null || w < 1 || h < 1 || w > 4000 || h > 4000 || (turned != null && (degrees == null || Math.abs(degrees) > 3600))
  const ok = async () => {
    if (bad || w == null || h == null) return false
    const resized = !size || Math.abs(w - size[0]) > 0.05 || Math.abs(h - size[1]) > 0.05
    const turn = turned != null && degrees != null && Math.abs(degrees - turned) > 0.05
    if (resized && (await run('image.size', { width: w, height: h, lockAspect: false })) == null) return false
    if (turn && (await run('arrange.rotation', { rotation: degrees })) == null) return false
    return true
  }
  return (
    <DialogShell title={t('pictureSizeTitle')} testId="doc-picture-size" onOk={ok} okDisabled={bad}>
      <Row label={t('pictureWidth')}>
        <span className="doc-dialog-measure">
          <TextInput inputMode="decimal" value={width} onChange={(event) => typeWidth(event.target.value)} data-testid="doc-picture-size-width" />
          <span className="doc-dialog-suffix">{t('unit.pt')}</span>
        </span>
      </Row>
      <Row label={t('pictureHeight')}>
        <span className="doc-dialog-measure">
          <TextInput inputMode="decimal" value={height} onChange={(event) => typeHeight(event.target.value)} data-testid="doc-picture-size-height" />
          <span className="doc-dialog-suffix">{t('unit.pt')}</span>
        </span>
      </Row>
      <Checkbox label={t('pictureLock')} checked={lock} onChange={setLock} testId="doc-picture-size-lock" />
      {turned != null ? (
        <Row label={t('pictureRotation')}>
          <span className="doc-dialog-measure">
            <TextInput inputMode="decimal" value={rotation} onChange={(event) => setRotation(event.target.value)} data-testid="doc-picture-size-rotation" />
            <span className="doc-dialog-suffix">°</span>
          </span>
        </Row>
      ) : null}
    </DialogShell>
  )
}
