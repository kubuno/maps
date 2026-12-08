/**
 * Code-behind of `MapsSketchPanel.kbcontrol` (converted from `MapsSketchPanel.tsx` by @kubuno/views-migrate).
 */
import { type MouseEventArgs } from '@kubuno/views'
import { useEffect } from "react"
import { useTranslation } from "react-i18next"
import { Ruler, Shapes, MapPin, Type, Spline, Pentagon, Circle as CircleIcon } from "lucide-react"
import { SKETCH_COLORS } from "../services/mapSketch"
import type { useSketch } from "./useSketch"

import { ViewBase } from './MapsSketchPanel.kbcontrol'
import * as __parts from './MapsSketchPanel.parts'

type SketchApi = ReturnType<typeof useSketch>

const KIND_ICON: Record<string, typeof Ruler> = {
  'pin': MapPin, 'text': Type, 'line': Spline, 'polygon': Pentagon, 'circle': CircleIcon,
  'measure-line': Ruler, 'measure-area': Shapes,
}

export type MapsSketchPanelProps = { s: SketchApi; allowSharing?: boolean }

export class MapsSketchPanel extends ViewBase {
  tr!: MapsSketchPanelStores['t']

  /** The screen's hooks that read nothing of the view (stores, translations…), as the TSX called them. React's rules apply: `use()` runs them on every render. */
  useStores() {
    const { t } = useTranslation('maps')
    return { t }
  }

  /** The screen's hooks that read its members (run after the fields of `useStores()` are set). React's rules apply: `use()` runs them on every render. */
  useHooks() {
    useEffect(() => { this.props.s.loadSketches() }, [])
    return {  }
  }

  /** Runs the hooks and publishes what they give as fields (the bindings, the getters and the methods read them). */
  use(): void {
    const s = this.useStores()
    this.publish({ tr: s.t })
    this.useHooks()
  }

  get allowSharing() {
    return this.props.allowSharing ?? true
  }

  get multiActive(): boolean {
    return ['line', 'polygon', 'measure-line', 'measure-area'].includes(this.props.s.tool)
  }

  get part1_props() {
    return this.memo('part1_props', [this.props, this.tr], () => ({ s: this.props.s, t: this.tr }))
  }

  /** A part of the screen still written in React (a list callback destructuring its item). */
  get Part1() {
    return __parts.Part1
  }

  /** A part of the screen still written in React (<button> with a computed style). */
  get Part2() {
    return __parts.Part2
  }

  /** The rows of the Repeater over `SKETCH_COLORS`. */
  get rows_sketch_colors() {
    return this.memo('rows_sketch_colors', [this.props], () => SKETCH_COLORS.map((c) => {
      return { c, part2_props: { c: c, s: this.props.s }, key: c }
    }))
  }

  get show_s_tool_none() {
    return this.props.s.tool !== 'none'
  }

  get text() {
    if (!(this.props.s.tool !== 'none')) return undefined as never
    return this.props.s.tool === 'circle'
            ? this.tr('maps_sketch_hint_circle', { defaultValue: 'Cliquez le centre, puis le bord.' })
            : this.multiActive
              ? this.tr('maps_sketch_hint_multi', { defaultValue: 'Cliquez pour ajouter des points, double-cliquez pour terminer.' })
              : this.tr('maps_sketch_hint_point', { defaultValue: 'Cliquez sur la carte pour placer.' })
  }

  get show_multi_active_s_draft_count() {
    if (!(this.props.s.tool !== 'none')) return undefined as never
    return this.multiActive && this.props.s.draftCount > 0
  }

  get text2() {
    return this.memo('text2', [this.tr, this.props, this.multiActive], () => {
      if (!(this.props.s.tool !== 'none') || !(this.multiActive && this.props.s.draftCount > 0)) return undefined as never
      return [" ", this.tr('maps_sketch_finish', { defaultValue: 'Terminer' }), " (", ((v: unknown) => (v == null || typeof v === 'boolean' ? null : String(v)))(this.props.s.draftCount), ")"] as unknown as string
    })
  }

  get text3() {
    return this.memo('text3', [this.tr, this.props, this.multiActive], () => {
      if (!(this.props.s.tool !== 'none') || !(this.multiActive && this.props.s.draftCount > 0)) return undefined as never
      return [" ", this.tr('common_cancel', { defaultValue: 'Annuler' })] as unknown as string
    })
  }

  get show_s_features() {
    return this.props.s.features.length > 0
  }

  /** A part of the screen still written in React (<span> with a computed style). */
  get Part3() {
    if (!(this.props.s.features.length > 0)) return undefined as never
    return __parts.Part3
  }

  /** A part of the screen still written in React (<Icon> is no .kbview element (a local or dynamic component)). */
  get Part4() {
    if (!(this.props.s.features.length > 0)) return undefined as never
    return __parts.Part4
  }

  /** A part of the screen still written in React (<input> has no .kbview element yet). */
  get Part5() {
    if (!(this.props.s.features.length > 0)) return undefined as never
    return __parts.Part5
  }

  /** The rows of the Repeater over `s.features`. */
  get rows_features() {
    return this.memo('rows_features', [this.props, this.tr], () => {
      if (!(this.props.s.features.length > 0)) return undefined as never
      return this.props.s.features.map((f) => {
      const Icon = KIND_ICON[f.kind] ?? MapPin
      const editable = f.kind === 'pin' || f.kind === 'text'
      return { f, Icon, editable, part3_props: ((this.props.s.features.length > 0)) ? ({ f: f }) : undefined, part4_props: ((this.props.s.features.length > 0)) ? ({ Icon: Icon }) : undefined, show_not_editable: ((this.props.s.features.length > 0)) ? (!(editable)) : undefined, part5_props: ((this.props.s.features.length > 0) && (editable)) ? ({ f: f, s: this.props.s }) : undefined, span_text: ((this.props.s.features.length > 0) && (!(editable))) ? (f.label || this.tr(`maps_kind_${f.kind.replace('-', '_')}`, { defaultValue: f.kind })) : undefined, key: f.id }
    })
    })
  }

  get text4() {
    return this.memo('text4', [this.tr, this.props], () => {
      if (!(this.props.s.features.length > 0)) return undefined as never
      return [" ", this.tr('common_undo', { defaultValue: 'Annuler' })] as unknown as string
    })
  }

  get text5() {
    return this.memo('text5', [this.tr, this.props], () => {
      if (!(this.props.s.features.length > 0)) return undefined as never
      return [" ", this.tr('maps_sketch_clear', { defaultValue: 'Tout effacer' })] as unknown as string
    })
  }

  /** A part of the screen still written in React (<input> has no .kbview element yet). */
  get Part6() {
    return __parts.Part6
  }

  get enabled_unless_s_busy() {
    return !(this.props.s.busy)
  }

  get text6() {
    return this.memo('text6', [this.tr], () => [" ", this.tr('common_save', { defaultValue: 'Enregistrer' })] as unknown as string)
  }

  get enabled_unless_s_busy2() {
    if (!(this.allowSharing)) return undefined as never
    return !(this.props.s.busy)
  }

  get show_s_share_url() {
    return !!(this.props.s.shareUrl)
  }

  get p_text() {
    return this.memo('p_text', [this.tr, this.props], () => {
      if (!(this.props.s.shareUrl)) return undefined as never
      return [this.tr('maps_sketch_shared', { defaultValue: 'Lien copié :' }), " ", ((v: unknown) => (v == null || typeof v === 'boolean' ? null : String(v)))(this.props.s.shareUrl)] as unknown as string
    })
  }

  get new_tooltip() {
    return this.tr('maps_sketch_new', { defaultValue: 'Nouveau' })
  }

  get share_tooltip() {
    return this.tr('maps_sketch_share', { defaultValue: 'Partager' })
  }

  get saved_title() {
    return this.tr('maps_sketch_saved', { defaultValue: 'Mes croquis' })
  }

  get show_s_sketches() {
    return this.props.s.sketches.length > 0
  }

  /** The rows of the Repeater over `s.sketches`. */
  get rows_sketches() {
    return this.memo('rows_sketches', [this.props, this.tr], () => {
      if (!(this.props.s.sketches.length > 0)) return undefined as never
      return this.props.s.sketches.map((sk) => {
      return { sk, div_class: ((this.props.s.sketches.length > 0)) ? (`flex items-center gap-2 px-2 py-1.5 rounded-lg hover:bg-surface-1 group ${sk.id === this.props.s.currentId ? 'bg-primary-light' : ''}`) : undefined, p_text: ((this.props.s.sketches.length > 0)) ? ([((v: unknown) => (v == null || typeof v === 'boolean' ? null : String(v)))(sk.feature_count), " · ", ((v: unknown) => (v == null || typeof v === 'boolean' ? null : String(v)))(sk.is_public ? this.tr('maps_sketch_public', { defaultValue: 'public' }) : this.tr('maps_sketch_private', { defaultValue: 'privé' }))] as unknown as string) : undefined, key: sk.id }
    })
    })
  }

  get text7() {
    return this.memo('text7', [this.tr], () => [" ", this.tr('maps_sketch_stop_tool', { defaultValue: 'Désactiver l\'outil' })] as unknown as string)
  }

  panel_click(_sender: unknown, _args: MouseEventArgs) {
    if (!(this.props.s.tool !== 'none') || !(this.multiActive && this.props.s.draftCount > 0)) return undefined as never
    return (this.props.s.finishDraft)?.()
  }

  panel_click2(_sender: unknown, _args: MouseEventArgs) {
    if (!(this.props.s.tool !== 'none') || !(this.multiActive && this.props.s.draftCount > 0)) return undefined as never
    this.props.s.setTool(this.props.s.tool)
  }

  panel_click3(_sender: unknown, args: MouseEventArgs) {
    const { f } = args.row as RowOf_rows_features
    if (!(this.props.s.features.length > 0)) return undefined as never
    this.props.s.removeFeature(f.id)
  }

  panel_click4(_sender: unknown, _args: MouseEventArgs) {
    if (!(this.props.s.features.length > 0)) return undefined as never
    return (this.props.s.undo)?.()
  }

  panel_click5(_sender: unknown, _args: MouseEventArgs) {
    if (!(this.props.s.features.length > 0)) return undefined as never
    return (this.props.s.clearAll)?.()
  }

  panel_click6(_sender: unknown, _args: MouseEventArgs) {
    return (this.props.s.saveSketch)?.()
  }

  panel_click7(_sender: unknown, _args: MouseEventArgs) {
    return (this.props.s.newSketch)?.()
  }

  panel_click8(_sender: unknown, _args: MouseEventArgs) {
    if (!(this.allowSharing)) return undefined as never
    this.props.s.shareSketch()
  }

  panel_click9(_sender: unknown, args: MouseEventArgs) {
    const { sk } = args.row as RowOf_rows_sketches
    if (!(this.props.s.sketches.length > 0)) return undefined as never
    this.props.s.openSketch(sk.id)
  }

  panel_click10(_sender: unknown, args: MouseEventArgs) {
    const { sk } = args.row as RowOf_rows_sketches
    if (!(this.props.s.sketches.length > 0)) return undefined as never
    this.props.s.deleteSketch(sk.id)
  }

  panel_click11(_sender: unknown, _args: MouseEventArgs) {
    this.props.s.setTool('none')
  }

}

type RowOf_rows_features = MapsSketchPanel['rows_features'][number]
type RowOf_rows_sketches = MapsSketchPanel['rows_sketches'][number]

/** What `useStores()` gives (the types of the fields it fills). */
export type MapsSketchPanelStores = ReturnType<MapsSketchPanel['useStores']>

/** What `useHooks()` gives (the types of the fields it fills). */
export type MapsSketchPanelHooks = ReturnType<MapsSketchPanel['useHooks']>

export default MapsSketchPanel.component()
