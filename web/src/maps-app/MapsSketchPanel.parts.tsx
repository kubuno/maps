/**
 * The parts of `MapsSketchPanel.kbcontrol` still written in React (the codemod could not convert them; see the
 * TODO comments in the view). Each is rendered by a `<ReactHost>` with the values it reads as props.
 */
import { Ruler, Shapes, MapPin, Type, Spline, Pentagon, Circle as CircleIcon } from "lucide-react"
import type { Tool } from "./useSketch"
import type { MapsSketchPanel } from './MapsSketchPanel'
const TOOLS: { id: Tool; tk: string; fallback: string; icon: typeof Ruler }[] = [
  { id: 'measure-line', tk: 'maps_tool_measure_dist', fallback: 'Distance', icon: Ruler },
  { id: 'measure-area', tk: 'maps_tool_measure_area', fallback: 'Surface',  icon: Shapes },
  { id: 'pin',          tk: 'maps_tool_pin',          fallback: 'Épingle',  icon: MapPin },
  { id: 'text',         tk: 'maps_tool_text',         fallback: 'Texte',    icon: Type },
  { id: 'line',         tk: 'maps_tool_line',         fallback: 'Ligne',    icon: Spline },
  { id: 'polygon',      tk: 'maps_tool_polygon',      fallback: 'Polygone', icon: Pentagon },
  { id: 'circle',       tk: 'maps_tool_circle',       fallback: 'Cercle',   icon: CircleIcon },
]

export function Part1({ s, t }: { s: NonNullable<MapsSketchPanel['props']['s']>; t: NonNullable<MapsSketchPanel['tr']> }) {
  return (
    <>{TOOLS.map(({ id, tk, fallback, icon: Icon }) => {
              const active = s.tool === id
              return (
                <button key={id} title={t(tk, { defaultValue: fallback })}
                  onClick={() => s.setTool(active ? 'none' : id)}
                  className={`flex flex-col items-center gap-1 py-2 rounded-lg border text-[10px] font-medium transition-colors ${
                active ? 'bg-primary text-white border-primary' : 'bg-surface-0 text-text-secondary border-border hover:bg-surface-1'
              }`}>
                  <Icon size={16} />
                  <span className="truncate max-w-full">{t(tk, { defaultValue: fallback })}</span>
                </button>
              )
            })}</>
  )
}

export function Part2({ c, s }: { c: NonNullable<MapsSketchPanel['rows_sketch_colors']>[number]['c']; s: NonNullable<MapsSketchPanel['props']['s']> }) {
  return (
    <button key={c} onClick={() => s.setColor(c)}
                className={`w-5 h-5 rounded-full border-2 transition-transform ${s.color === c ? 'scale-110 border-text-primary' : 'border-white'}`}
                style={{ background: c }} aria-label={c} />
  )
}

export function Part3({ f }: { f: NonNullable<MapsSketchPanel['rows_features']>[number]['f'] }) {
  return (
    <span className="w-2.5 h-2.5 rounded-full flex-shrink-0" style={{ background: f.color }} />
  )
}

export function Part4({ Icon }: { Icon: NonNullable<MapsSketchPanel['rows_features']>[number]['Icon'] }) {
  return (
    <Icon size={13} className="text-text-tertiary flex-shrink-0" />
  )
}

export function Part5({ f, s }: { f: NonNullable<MapsSketchPanel['rows_features']>[number]['f']; s: NonNullable<MapsSketchPanel['props']['s']> }) {
  return (
    <input
                        value={f.label ?? ''}
                        onChange={e => s.updateFeature(f.id, { label: e.target.value })}
                        className="flex-1 min-w-0 bg-transparent text-xs text-text-primary focus:outline-none border-b border-transparent focus:border-border"
                      />
  )
}

export function Part6({ s, t }: { s: NonNullable<MapsSketchPanel['props']['s']>; t: NonNullable<MapsSketchPanel['tr']> }) {
  return (
    <input
              value={s.name}
              onChange={e => s.setName(e.target.value)}
              placeholder={t('maps_sketch_name', { defaultValue: 'Nom du croquis' })}
              className="w-full px-2.5 py-1.5 rounded-lg border border-border bg-surface-0 text-sm focus:outline-none focus:border-primary"
            />
  )
}
