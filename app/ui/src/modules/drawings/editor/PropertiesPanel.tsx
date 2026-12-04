// The properties island on the left of the sheet, like Excalidraw's: the style of the selection, or of what the active
// tool draws next. Only the sections that apply to what is selected are shown.
import type { ReactNode } from 'react';
import { S } from '@/lib/strings';
import { cn } from '@/lib/cn';
import { Icon } from '@/components/sketch/Icon';
import { INK, RoughSvg } from '@/components/sketch/rough';
import { useEditor } from '../editorStore';
import { duplicateSelection, eraseSelection, restack } from '../actions';
import { bindingOf, FILLS, INKS, styleOf, type Arrowhead, type DrawingElement, type FillRole, type Ink, type Style } from '../model';

const INK_BG: Record<Ink, string> = {
  ink: 'bg-ink',
  pencil: 'bg-ink-muted',
  blue: 'bg-pen-blue',
  green: 'bg-pen-green',
  red: 'bg-pen-red',
  orange: 'bg-pen-orange',
};
const FILL_BG: Record<FillRole, string> = {
  yellow: 'bg-highlight-yellow',
  blue: 'bg-highlight-blue',
  green: 'bg-highlight-green',
  pink: 'bg-highlight-pink',
  orange: 'bg-highlight-orange',
  red: 'bg-highlight-red',
  pencil: 'bg-highlight-pencil',
};

type Part = 'shape' | 'connector' | 'pen' | 'highlighter' | 'text';

const partOf = (el: DrawingElement): Part =>
  el.kind === 'stroke' ? (el.shape === 'highlighter' ? 'highlighter' : 'pen') : el.kind;

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <fieldset className="flex flex-col gap-1">
      <legend className="wd-text-badge mb-1 text-ink-muted">{title}</legend>
      <div className="flex flex-wrap gap-1">{children}</div>
    </fieldset>
  );
}

function Choice({ on, label, onClick, children }: { on: boolean; label: string; onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" aria-pressed={on} aria-label={label} title={label} onClick={onClick} className={cn('btn-quiet rounded-sketch-1', on && 'bg-highlight-yellow')}>
      {children}
    </button>
  );
}

function Swatch({ on, label, className, onClick }: { on: boolean; label: string; className: string; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-pressed={on}
      aria-label={label}
      title={label}
      onClick={onClick}
      className={cn('size-6 rounded-blob border-2 border-ink', className, on && 'ring-2 ring-ink ring-offset-2 ring-offset-surface')}
    />
  );
}

/** A short sample line in a width, dash or sloppiness. */
function LineSample({ width = 2, dash, roughness = 0, seed }: { width?: number; dash?: string; roughness?: number; seed: number }) {
  if (roughness > 0) {
    return (
      <RoughSvg
        id={`drawing-line:${roughness}`}
        viewBox={[24, 24]}
        className="size-5"
        draw={(g) => [g.curve([[3, 16], [9, 9], [15, 15], [21, 8]], { ...INK, strokeWidth: 2, roughness: roughness * 1.2, seed })]}
      />
    );
  }
  return (
    <svg viewBox="0 0 24 24" className="size-5" aria-hidden>
      <path d="M 3 16 C 9 9, 15 15, 21 8" style={{ fill: 'none', stroke: 'currentColor', strokeWidth: width, strokeDasharray: dash, strokeLinecap: 'round' }} />
    </svg>
  );
}

function HeadSample({ head, flip }: { head: Arrowhead; flip?: boolean }) {
  return (
    <svg viewBox="0 0 24 24" className="size-5" aria-hidden style={{ transform: flip ? 'scaleX(-1)' : undefined }}>
      <line x1={3} y1={12} x2={19} y2={12} style={{ stroke: 'currentColor', strokeWidth: 2 }} />
      {head === 'arrow' && <polyline points="13,7 19,12 13,17" style={{ fill: 'none', stroke: 'currentColor', strokeWidth: 2 }} />}
      {head === 'triangle' && <polygon points="13,7 20,12 13,17" style={{ fill: 'currentColor' }} />}
      {head === 'dot' && <circle cx={19} cy={12} r={3} style={{ fill: 'currentColor' }} />}
      {head === 'bar' && <line x1={19} y1={6} x2={19} y2={18} style={{ stroke: 'currentColor', strokeWidth: 2 }} />}
    </svg>
  );
}

const HEADS: Arrowhead[] = ['none', 'arrow', 'triangle', 'dot', 'bar'];

export function PropertiesPanel() {
  const tool = useEditor((s) => s.tool);
  const selection = useEditor((s) => s.selection);
  const elements = useEditor((s) => s.elements);
  const current = useEditor((s) => s.current);
  const setStyle = useEditor((s) => s.setStyle);
  const commit = useEditor((s) => s.commit);
  const editing = useEditor((s) => s.editingId);

  const selected = selection.map((id) => elements[id]).filter((e): e is DrawingElement => !!e);
  const toolPart: Part | null =
    tool === 'shape' ? 'shape' : tool === 'arrow' || tool === 'line' ? 'connector' : tool === 'pen' ? 'pen' : tool === 'highlighter' ? 'highlighter' : tool === 'text' ? 'text' : null;
  const parts = new Set<Part>(selected.length ? selected.map(partOf) : toolPart ? [toolPart] : []);
  if (parts.size === 0 || editing) return null;
  const s: Style = selected.length ? styleOf(selected[0]) : current;
  const has = (...p: Part[]) => p.some((x) => parts.has(x));
  const set = (patch: Partial<Style>) => setStyle(patch);
  const P = S.drawings.props;
  const connectors = selected.filter((e) => e.kind === 'connector');
  const route = connectors.length ? bindingOf(connectors[0]).route : tool === 'line' ? 'straight' : 'elbow';
  const setRoute = (r: 'straight' | 'elbow') => commit(connectors.map((c) => ({ ...c, binding: { ...c.binding, route: r } })));

  return (
    <aside
      aria-label={P.panel}
      className="sketchy absolute left-3 top-16 z-10 flex w-48 flex-col gap-3 overflow-y-auto rounded-sketch-2 bg-surface p-3 text-ink"
      // Clear of the tool bar above and the zoom bar below.
      style={{ maxHeight: 'calc(100% - 9rem)' }}
    >
      {has('shape', 'connector', 'pen', 'text') && (
        <Section title={P.stroke}>
          {INKS.map((c) => (
            <Swatch key={c} on={s.stroke === c} label={P.colours[c]} className={INK_BG[c]} onClick={() => set({ stroke: c })} />
          ))}
        </Section>
      )}
      {has('shape') && (
        <Section title={P.background}>
          <button
            type="button"
            aria-pressed={s.fill === 'none'}
            aria-label={P.none}
            title={P.none}
            onClick={() => set({ fill: 'none' })}
            className={cn('flex size-6 items-center justify-center rounded-blob border-2 border-ink bg-surface', s.fill === 'none' && 'ring-2 ring-ink ring-offset-2 ring-offset-surface')}
          >
            <Icon name="close" className="size-4 text-ink-muted" />
          </button>
          {FILLS.map((c) => (
            <Swatch key={c} on={s.fill === c} label={P.colours[c]} className={FILL_BG[c]} onClick={() => set({ fill: c })} />
          ))}
        </Section>
      )}
      {has('highlighter') && !has('shape') && (
        <Section title={P.highlighterColour}>
          {FILLS.map((c) => (
            <Swatch key={c} on={(s.fill === 'none' ? 'yellow' : s.fill) === c} label={P.colours[c]} className={FILL_BG[c]} onClick={() => set({ fill: c })} />
          ))}
        </Section>
      )}
      {has('shape') && s.fill !== 'none' && (
        <Section title={P.fillStyle}>
          {(['hachure', 'cross', 'solid'] as const).map((f) => (
            <Choice key={f} on={s.fillStyle === f} label={P[f]} onClick={() => set({ fillStyle: f })}>
              <RoughSvg
                id={`drawing-fill:${f}`}
                viewBox={[24, 24]}
                className="size-5"
                draw={(g) => [g.rectangle(4, 4, 16, 16, { ...INK, strokeWidth: 1.5, roughness: 0.6, seed: 4, fill: 'currentColor', fillStyle: f === 'cross' ? 'cross-hatch' : f, hachureGap: 4 })]}
              />
            </Choice>
          ))}
        </Section>
      )}
      {has('shape', 'connector', 'pen', 'highlighter') && (
        <Section title={P.width}>
          {(['s', 'm', 'l'] as const).map((w, i) => (
            <Choice key={w} on={s.width === w} label={P.widths[w]} onClick={() => set({ width: w })}>
              <LineSample width={[1.5, 3, 5][i]} seed={1} />
            </Choice>
          ))}
        </Section>
      )}
      {has('shape', 'connector') && (
        <Section title={P.dash}>
          {(['solid', 'dashed', 'dotted'] as const).map((d) => (
            <Choice key={d} on={s.dash === d} label={P.dashes[d]} onClick={() => set({ dash: d })}>
              <LineSample dash={d === 'dashed' ? '5 4' : d === 'dotted' ? '0.5 4' : undefined} seed={1} />
            </Choice>
          ))}
        </Section>
      )}
      {has('shape', 'connector') && (
        <Section title={P.sloppiness}>
          {([0, 1, 2] as const).map((r) => (
            <Choice key={r} on={s.roughness === r} label={P.roughness[r]} onClick={() => set({ roughness: r })}>
              <LineSample roughness={r} seed={5} />
            </Choice>
          ))}
        </Section>
      )}
      {has('shape') && (
        <Section title={P.edges}>
          {(['sharp', 'round'] as const).map((k) => (
            <Choice key={k} on={s.edges === k} label={P.edgeKinds[k]} onClick={() => set({ edges: k })}>
              <svg viewBox="0 0 24 24" className="size-5" aria-hidden>
                <path d={k === 'sharp' ? 'M 5 19 L 5 5 L 19 5' : 'M 5 19 L 5 11 Q 5 5 11 5 L 19 5'} style={{ fill: 'none', stroke: 'currentColor', strokeWidth: 2 }} />
              </svg>
            </Choice>
          ))}
        </Section>
      )}
      {has('connector') && (
        <>
          <Section title={P.route}>
            {(['straight', 'elbow'] as const).map((r) => (
              <Choice key={r} on={route === r} label={P.routes[r]} onClick={() => setRoute(r)}>
                <svg viewBox="0 0 24 24" className="size-5" aria-hidden>
                  <path d={r === 'straight' ? 'M 4 19 L 20 5' : 'M 4 19 L 12 19 L 12 5 L 20 5'} style={{ fill: 'none', stroke: 'currentColor', strokeWidth: 2 }} />
                </svg>
              </Choice>
            ))}
          </Section>
          <Section title={`${P.arrowheads}: ${P.start}`}>
            {HEADS.map((h) => (
              <Choice key={h} on={s.start === h} label={P.heads[h]} onClick={() => set({ start: h })}>
                <HeadSample head={h} flip />
              </Choice>
            ))}
          </Section>
          <Section title={`${P.arrowheads}: ${P.end}`}>
            {HEADS.map((h) => (
              <Choice key={h} on={s.end === h} label={P.heads[h]} onClick={() => set({ end: h })}>
                <HeadSample head={h} />
              </Choice>
            ))}
          </Section>
        </>
      )}
      {has('shape', 'connector', 'text') && (
        <>
          <Section title={P.font}>
            {(['hand', 'body', 'code'] as const).map((f) => (
              <Choice key={f} on={s.font === f} label={P.fonts[f]} onClick={() => set({ font: f })}>
                <span className={cn('px-1', f === 'hand' ? 'wd-text-label' : f === 'code' ? 'wd-text-code' : 'wd-text-body-strong')}>Aa</span>
              </Choice>
            ))}
          </Section>
          <Section title={P.fontSize}>
            {(['s', 'm', 'l', 'xl'] as const).map((z) => (
              <Choice key={z} on={s.fontSize === z} label={P.fontSizes[z]} onClick={() => set({ fontSize: z })}>
                <span className="wd-text-badge px-1">{z.toUpperCase()}</span>
              </Choice>
            ))}
          </Section>
          {has('shape', 'text') && (
            <Section title={P.align}>
              {(['left', 'center', 'right'] as const).map((a) => (
                <Choice key={a} on={s.align === a} label={P.aligns[a]} onClick={() => set({ align: a })}>
                  <svg viewBox="0 0 24 24" className="size-5" aria-hidden>
                    {[6, 11, 16].map((y, i) => {
                      const w = i === 1 ? 10 : 16;
                      const x = a === 'left' ? 4 : a === 'right' ? 20 - w : 12 - w / 2;
                      return <line key={y} x1={x} y1={y} x2={x + w} y2={y} style={{ stroke: 'currentColor', strokeWidth: 2, strokeLinecap: 'round' }} />;
                    })}
                  </svg>
                </Choice>
              ))}
            </Section>
          )}
        </>
      )}
      <fieldset className="flex flex-col gap-1">
        <legend className="wd-text-badge mb-1 text-ink-muted">{P.opacity}</legend>
        <input
          type="range"
          min={10}
          max={100}
          step={10}
          value={s.opacity}
          aria-label={P.opacity}
          onChange={(e) => set({ opacity: Number(e.target.value) })}
          className="w-full accent-ink"
        />
      </fieldset>
      {selected.length > 0 && (
        <>
          <Section title={P.layers}>
            <Choice on={false} label={P.toBack} onClick={() => restack('back')}>
              <Icon name="toBack" className="size-5" />
            </Choice>
            <Choice on={false} label={P.backward} onClick={() => restack('backward')}>
              <Icon name="chevron" className="size-5" />
            </Choice>
            <Choice on={false} label={P.forward} onClick={() => restack('forward')}>
              <Icon name="chevronUp" className="size-5" />
            </Choice>
            <Choice on={false} label={P.toFront} onClick={() => restack('front')}>
              <Icon name="toFront" className="size-5" />
            </Choice>
          </Section>
          <Section title={P.actions}>
            <Choice on={false} label={P.duplicate} onClick={duplicateSelection}>
              <Icon name="copy" className="size-5" />
            </Choice>
            <Choice on={false} label={P.delete} onClick={eraseSelection}>
              <Icon name="trash" className="size-5" />
            </Choice>
          </Section>
        </>
      )}
    </aside>
  );
}
