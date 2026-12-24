import { invoke } from "@tauri-apps/api/core";
import { type ReactNode, useCallback, useContext, useEffect, useRef, useState } from "react";
import { ClockPill, type PillLook, useFaceTime } from "./clock-face";
import { whileInBackground } from "./config";
import { Card, Row, Toggle } from "./controls";
import { LyricPreview } from "./lyric-preview";
import { SearchingContext } from "./quicksetup";

/** The island's own choices, shared with its right-click menu. */
export interface IslandLook {
  clockStyle: number;
  lyricStyle: number;
  lyrics: boolean;
  hideTimeWithMusic: boolean;
  /** The island's colours now, `0xRRGGBB`; the island writes these itself. */
  pill: number;
  ink: number;
}

const CLOCKS = ["Classic", "Split time", "Side day", "Shadow number", "Orbit dial", "Sun & moon", "Dot matrix",
  "Flip cards", "Week row", "Aurora", "Hollow hour", "Minute ruler", "Light and bold"];
const LYRICS = [
  "Silk scroll", "Word glow", "Color fill", "One word", "Rise in", "Typewriter", "Gradient flow",
  "Soft glow", "Moving capsule", "Wave", "Roll up", "Zoom focus", "Underline trail", "Fade drift",
  "Spotlight", "Glass pill", "Neon vapor", "Fade type", "Spring pop", "Marker",
];

/** Sent after a reset, so the page reads the island's choices again. */
const LOOK_CHANGED = "island-look-changed";

/** Puts everything the island's right-click menu keeps back to the factory look. */
export const resetIslandLook = () =>
  invoke("reset_island_look")
    .catch(() => undefined)
    .then(() => { window.dispatchEvent(new Event(LOOK_CHANGED)); });

export function useIslandLook() {
  const [look, setLook] = useState<IslandLook | null>(null);

  // Read again on focus: the island's right-click menu changes these too.
  useEffect(() => {
    let alive = true;
    const read = () => void invoke<IslandLook>("get_island_look").then((next) => alive && setLook(next)).catch(() => undefined);
    // The island writes its colours a moment after a reset.
    let later = 0;
    const again = () => { read(); later = window.setTimeout(read, 600); };
    read();
    window.addEventListener("focus", read);
    window.addEventListener(LOOK_CHANGED, again);
    const stop = whileInBackground(read);
    return () => {
      alive = false;
      stop();
      window.clearTimeout(later);
      window.removeEventListener("focus", read);
      window.removeEventListener(LOOK_CHANGED, again);
    };
  }, []);

  const set = useCallback((patch: Partial<IslandLook>) => {
    setLook((current) => {
      if (!current) return current;
      const next = { ...current, ...patch };
      void invoke("set_island_look", { look: next }).catch(() => undefined);
      return next;
    });
  }, []);
  return { look, set };
}

const hex = (colour: number) => `#${colour.toString(16).padStart(6, "0")}`;
export const lookColours = (look: IslandLook): PillLook => ({ pill: hex(look.pill), ink: hex(look.ink) });

interface GalleryProps {
  label: string;
  names: readonly string[];
  value: number;
  className: string;
  onChange: (value: number) => void;
  /** The picture for one choice; `lively` while it is chosen or pointed at. */
  picture: (index: number, lively: boolean) => ReactNode;
}

/** Cards with a picture of each choice. Arrow keys move, like radio buttons. */
function Gallery({ label, names, value, className, onChange, picture }: GalleryProps) {
  const [over, setOver] = useState(-1);
  const cards = useRef<(HTMLButtonElement | null)[]>([]);
  const move = (event: React.KeyboardEvent, index: number) => {
    const by = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    if (!by) return;
    event.preventDefault();
    const next = (index + by + names.length) % names.length;
    onChange(next);
    cards.current[next]?.focus();
  };
  return (
    <div className={`gallery ${className}`} role="radiogroup" aria-label={label} onMouseLeave={() => setOver(-1)}>
      {names.map((name, index) => (
        <button key={name} ref={(card) => { cards.current[index] = card; }} type="button" role="radio" className="gallery-card"
          aria-checked={index === value} tabIndex={index === value ? 0 : -1}
          onMouseEnter={() => setOver(index)} onFocus={() => setOver(index)} onBlur={() => setOver(-1)}
          onClick={() => onChange(index)} onKeyDown={(event) => move(event, index)}>
          <span className="gallery-art">{picture(index, index === value || index === over)}</span>
          <span className="gallery-name">{name}</span>
        </button>
      ))}
    </div>
  );
}

interface LookProps {
  look: IslandLook;
  set: (patch: Partial<IslandLook>) => void;
}

export function ClockStyles({ look, set }: LookProps) {
  const time = useFaceTime();
  const colours = lookColours(look);
  return (
    <Card title="Clock style">
      <div className="row gallery-row">
        <span className="row-text">
          <span className="row-label">{CLOCKS[look.clockStyle]}</span>
          <span className="row-hint">Pick a clock. Each one shows the time now, in your island's colours; it grows when you open the island. Point at a style to see it in motion.</span>
        </span>
        <Gallery label="Clock style" className="clock-gallery" names={CLOCKS} value={look.clockStyle}
          onChange={(clockStyle) => set({ clockStyle })}
          picture={(style, lively) => <ClockPill style={style} time={time} {...colours} scale={1.14} moving={lively} />} />
      </div>
    </Card>
  );
}

export function MusicOptions({ look, set, media }: LookProps & { media: boolean }) {
  const searching = useContext(SearchingContext);
  const [all, setAll] = useState(false);
  const colours = lookColours(look);
  const pill = { "--pill": colours.pill, "--ink": colours.ink } as React.CSSProperties;
  return (
    <>
      <Card title="Music and lyrics">
        {!media && <p className="card-note">Turn on Music and media on the Content tab to see songs and lyrics.</p>}
        <Row label="Live lyrics" hint="The line being sung, on the island while music plays.">
          <Toggle label="Live lyrics" checked={look.lyrics} onChange={(lyrics) => set({ lyrics })} />
        </Row>
        <Row label="Hide time while music plays" hint="The whole island shows the song, with the next line under the one being sung.">
          <Toggle label="Hide time while music plays" checked={look.hideTimeWithMusic}
            onChange={(hideTimeWithMusic) => set({ hideTimeWithMusic })} />
        </Row>
      </Card>
      <Card title="Lyrics style">
        <div className="row gallery-row" style={pill}>
          <div className="lyric-now">
            <span className="row-text">
              <span className="row-label">{LYRICS[look.lyricStyle]}</span>
              <span className="row-hint">How the words move. Point at a style to see it in motion.</span>
            </span>
            <span className="lyric-pill lyric-stage"><LyricPreview style={look.lyricStyle} moving={look.lyrics} /></span>
          </div>
          {all || searching ? (
            <Gallery label="Lyrics style" className="lyric-gallery" names={LYRICS} value={look.lyricStyle}
              onChange={(lyricStyle) => set({ lyricStyle, lyrics: true })}
              picture={(style, lively) => <span className="lyric-pill"><LyricPreview style={style} moving={lively} /></span>} />
          ) : null}
          {searching ? null : (
            <button type="button" className="push lyric-more" aria-expanded={all} onClick={() => setAll(!all)}>
              {all ? "Show fewer" : `See all ${LYRICS.length} styles`}
            </button>
          )}
        </div>
      </Card>
    </>
  );
}
