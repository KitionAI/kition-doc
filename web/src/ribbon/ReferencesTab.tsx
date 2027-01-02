import { BookOpenIcon, ListTreeIcon } from '@kition/tessera/icons/react'
import { CommandGroupButtons, CommandTab, RibbonGroup, useKitEditor } from '@kition/base/editor'
import { ChoiceMenu, Choices } from './ChoiceMenu'

/** The levels Add Text gives a paragraph in the table of contents; 0: none. */
const LEVELS = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9] as const
/** The citation styles the engine has (`citations.rs`); their names are the same in every language. */
const CITATION_STYLES = [['apa', 'APA'], ['mla', 'MLA'], ['chicago', 'Chicago'], ['ieee', 'IEEE']] as const

/** References: the engine's commands, with Add Text and the citations' Style as menus of their choices. */
export function ReferencesTab({ exclude }: { exclude: string[] }) {
  const { phrase: p, t } = useKitEditor()
  return (
    <>
      <RibbonGroup id="menu:References/Table of Contents" label={p('Table of Contents')} icon={ListTreeIcon}>
        <CommandGroupButtons path="References/Table of Contents" exclude={['toc.addText']} />
        <ChoiceMenu command="toc.addText" testId="doc-toc-add-text">
          <Choices command="toc.addText" param="level" choices={LEVELS.map((level) => [level, level ? t('tocLevel', { level }) : t('tocNone')])} />
        </ChoiceMenu>
      </RibbonGroup>
      <CommandTab menu="References" exclude={exclude} omit={['Table of Contents', 'Citations & Bibliography']} />
      <RibbonGroup id="menu:References/Citations & Bibliography" label={p('Citations & Bibliography')} icon={BookOpenIcon}>
        <CommandGroupButtons path="References/Citations & Bibliography" exclude={['citation.style']} />
        <ChoiceMenu command="citation.style" testId="doc-citation-style">
          <Choices command="citation.style" param="style" choices={CITATION_STYLES} />
        </ChoiceMenu>
      </RibbonGroup>
    </>
  )
}
