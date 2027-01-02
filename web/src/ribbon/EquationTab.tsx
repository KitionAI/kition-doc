import { useState } from 'react'
import { OmegaIcon, SigmaIcon, TypeIcon } from '@kition/tessera/icons/react'
import { CommandButton, CommandItem, MenuSeparator, RibbonButton, RibbonGroup, RibbonMenu, useEngineQuery, useKitEditor } from '@kition/base/editor'
import { Gallery } from '@kition/tessera/ui'
import { ChoiceMenu, Choices, Nothing } from './ChoiceMenu'

/** The structures the menu offers, of those the engine's gallery has (`math_gallery.rs`): what it writes and the key of its name. */
export const STRUCTURES = [
  ['frac.stacked', 'x/y', 'fraction'],
  ['script.sup', 'xⁿ', 'superscript'],
  ['script.sub', 'xₙ', 'subscript'],
  ['script.subsup', 'xₙᵐ', 'both'],
  ['rad.sqrt', '√', 'root'],
  ['rad.nth', 'ⁿ√', 'rootN'],
  ['int.plain', '∫', 'integral'],
  ['nary.sum', '∑', 'sum'],
  ['nary.prod', '∏', 'product'],
  ['lim.lim', 'lim', 'limit'],
  ['fn.sin', 'sin', 'sine'],
  ['brk.paren', '( )', 'parentheses'],
  ['brk.square', '[ ]', 'brackets'],
  ['brk.brace', '{ }', 'braces'],
  ['brk.cases2', '{', 'cases'],
  ['acc.bar', 'x̄', 'bar'],
  ['acc.rightArrow', 'x⃗', 'vector'],
  ['mat.2x2', '2 × 2', 'matrix2'],
  ['mat.3x3', '3 × 3', 'matrix3'],
] as const

const SYMBOLS = ['α', 'β', 'γ', 'δ', 'ε', 'θ', 'λ', 'μ', 'π', 'ρ', 'σ', 'φ', 'ω', 'Γ', 'Δ', 'Σ', 'Φ', 'Ω', '±', '×', '÷', '·', '≠', '≈', '≡', '≤', '≥', '∞', '∂', '∇', '∈', '∉', '⊂', '∪', '∩', '∀', '∃', '→', '⇒', '⇔', '∴', '∠']

const ALIGNMENTS = ['centerGroup', 'center', 'left', 'right'] as const

/** What can be done to the structure the caret is in, asked for when the menu opens. */
function StructureActions() {
  const { t } = useKitEditor()
  const actions = useEngineQuery<{ actions?: Array<{ level: number; action: string }> }>('equation.structureActions')?.actions
  if (!actions) return null
  return actions.length ? actions.map(({ level, action }) => <CommandItem key={`${level} ${action}`} command="equation.structure" params={{ action, level }} label={t(`equationAct.${action}`)} />) : <Nothing label={t('equationNoStructure')} />
}

/** How what is typed is read, as it is now. */
function InputFormats() {
  const now = useEngineQuery<{ format?: string }>('equation.inputFormat')?.format
  return <Choices command="equation.inputFormat" param="format" choices={[['unicode', 'UnicodeMath'], ['latex', 'LaTeX']]} now={now} />
}

/** Equation: what goes into the equation the caret is in, how it is shown, and out of it again. The engine's other equation commands are what typing and the keys do there, or answer an agent. */
export function EquationTab() {
  const { phrase: p, t, run, enabled } = useKitEditor()
  const [normal, setNormal] = useState(false)
  return (
    <>
      <RibbonGroup id="menu:Equation/Structures" label={p('Structures')} icon={SigmaIcon}>
        <RibbonMenu icon={SigmaIcon} label={p('Insert Structure')} size="large" disabled={!enabled('equation.insertStructure')} testId="doc-equation-structures">
          {STRUCTURES.map(([id, glyph, name]) => (
            <CommandItem key={id} command="equation.insertStructure" params={{ id }} label={`${t(`equationPart.${name}`)}  ${glyph}`} />
          ))}
        </RibbonMenu>
        <ChoiceMenu command="equation.structure" testId="doc-equation-structure">
          <StructureActions />
        </ChoiceMenu>
      </RibbonGroup>
      <RibbonGroup id="menu:Equation/Symbols" label={p('Symbols')} icon={OmegaIcon}>
        <RibbonMenu icon={OmegaIcon} label={p('Insert Symbol')} size="large" disabled={!enabled('equation.insertSymbol')} testId="doc-equation-symbols">
          <Gallery
            label={p('Insert Symbol')}
            cellRole="menuitem"
            columns={7}
            cellSize={28}
            disabled={!enabled('equation.insertSymbol')}
            className="doc-symbols"
            items={SYMBOLS.map((char) => ({ key: char, glyph: char, label: char, testId: `doc-equation-symbol-${char}` }))}
            onPick={(char) => void run('equation.insertSymbol', { char })}
            testId="doc-equation-symbol-grid"
          />
        </RibbonMenu>
      </RibbonGroup>
      <RibbonGroup id="menu:Equation/Conversions" label={p('Conversions')} icon={TypeIcon}>
        <ChoiceMenu command="equation.convert" testId="doc-equation-convert">
          <CommandItem command="equation.convert" params={{ to: 'professional' }} label={p('Professional')} />
          <CommandItem command="equation.convert" params={{ to: 'linear' }} label={p('Linear')} />
          <MenuSeparator />
          <CommandItem command="equation.convert" params={{ to: 'professional', all: true }} label={t('equationAllProfessional')} />
          <CommandItem command="equation.convert" params={{ to: 'linear', all: true }} label={t('equationAllLinear')} />
        </ChoiceMenu>
        <ChoiceMenu command="equation.inputFormat" testId="doc-equation-input">
          <InputFormats />
        </ChoiceMenu>
        <RibbonButton
          icon={TypeIcon}
          label={p('Normal Text')}
          pressed={normal}
          disabled={!enabled('equation.normalText')}
          onClick={() => void run('equation.normalText', { value: !normal }).then((answer) => answer != null && setNormal(!normal))}
          data-testid="doc-equation-normal"
        />
      </RibbonGroup>
      <RibbonGroup id="menu:Equation" label={p('Equation')} icon={SigmaIcon}>
        <ChoiceMenu command="equation.display" testId="doc-equation-display">
          <CommandItem command="equation.display" params={{ value: true }} label={t('equationOwnLine')} />
          <CommandItem command="equation.display" params={{ value: false }} label={t('equationInLine')} />
        </ChoiceMenu>
        <ChoiceMenu command="equation.justify" testId="doc-equation-justify">
          <Choices command="equation.justify" param="align" choices={ALIGNMENTS.map((align) => [align, t(`equationAlign.${align}`)])} />
        </ChoiceMenu>
        <CommandButton command="equation.number" label={p('Equation Number')} />
        <CommandButton command="equation.exit" label={p('Leave Equation')} />
      </RibbonGroup>
    </>
  )
}
