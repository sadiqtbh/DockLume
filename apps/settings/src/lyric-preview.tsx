import { type CSSProperties, useEffect, useRef, useState } from "react";

/**
 * A line of song in each of the island's lyric styles, as in
 * apps/island/lyric_styles.h: moving for the card that is chosen, pointed at or
 * focused, and a still frame for the others.
 */
const WORDS = ["Sing", "it", "back", "to", "me"];
const LENGTH = WORDS.join(" ").length;
const TINT = "#ffa04d";
const SPAN = 3000;
const STILL = 0.52;

const clamp = (value: number) => Math.min(1, Math.max(0, value));
const smooth = (value: number) => { const t = clamp(value); return t * t * (3 - 2 * t); };

/** Runs 0 to 1 again and again while `moving`. */
function useProgress(moving: boolean): number {
  const [progress, setProgress] = useState(STILL);
  const started = useRef(0);
  useEffect(() => {
    if (!moving || window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setProgress(STILL);
      return;
    }
    let frame = 0;
    started.current = performance.now() - STILL * SPAN;
    const step = (now: number) => {
      setProgress(((now - started.current) % SPAN) / SPAN);
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [moving]);
  return progress;
}

export function LyricPreview({ style, moving }: { style: number; moving: boolean }) {
  // The words are sung over the first four fifths, then the line rests.
  const sung = useProgress(moving) * 1.2;
  let from = 0;
  const words = WORDS.map((text) => {
    const start = from / LENGTH, end = (from + text.length) / LENGTH;
    from += text.length + 1;
    return { text, start, end, part: clamp((sung - start) / (end - start)), begun: sung >= start };
  });
  const current = Math.max(0, words.reduce((last, word, index) => (word.begun ? index : last), 0));
  const base = "var(--ink)";
  const faded = (alpha: number) => `color-mix(in srgb, var(--ink) ${Math.round(alpha * 100)}%, transparent)`;
  const wipe = (part: number, on: string, off: string): CSSProperties => ({
    backgroundImage: `linear-gradient(90deg, ${on} ${part * 100}%, ${off} ${part * 100 + 7}%)`,
    WebkitBackgroundClip: "text", backgroundClip: "text", color: "transparent",
  });
  const line = clamp(sung);

  if (style === 3) {
    const word = words[current];
    const age = smooth(((sung - (word?.start ?? 0)) * LENGTH) / 2);
    return <span className="lyric"><b style={{ fontSize: "1.3em", opacity: 0.4 + 0.6 * age, transform: `translateY(${(1 - age) * 5}px)` }}>{word?.text}</b></span>;
  }
  if (style === 5) {
    const typed = Math.round(line * LENGTH);
    return <span className="lyric"><span>{WORDS.join(" ").slice(0, typed)}</span><i className="lyric-cursor" style={{ background: TINT }} />
      <span style={{ opacity: 0 }}>{WORDS.join(" ").slice(typed)}</span></span>;
  }
  if (style === 6 || style === 16 || style === 0 || style === 2 || style === 10 || style === 12 || style === 19) {
    const inks: Record<number, [string, string]> = {
      0: [base, faded(0.4)], 2: [TINT, faded(0.4)], 6: ["", faded(0.38)], 10: [base, faded(0.5)],
      12: [base, faded(0.48)], 16: ["", faded(0.4)], 19: [base, faded(0.5)],
    };
    const [on, off] = inks[style] ?? [base, faded(0.4)];
    let look: CSSProperties = wipe(line, on, off);
    if (style === 6 || style === 16) {
      const [a, b, c] = style === 6 ? ["#6ad7ff", "#c58bff", "#ff8fb1"] : ["#f2a7d6", "#bcaaf8", "#a3def2"];
      const cut = line * 100;
      look = { ...look, backgroundImage: `linear-gradient(90deg, transparent ${cut}%, ${off} ${cut + 6}%), linear-gradient(90deg, ${a}, ${b} 50%, ${c})` };
      // The colours stop where the singing is.
      look.backgroundSize = `100% 100%, ${Math.max(1, cut + 3)}% 100%`;
      look.backgroundRepeat = "no-repeat";
      if (style === 16) look.filter = "drop-shadow(0 0 4px rgba(200,160,250,.55))";
    }
    const enter = style === 10 && moving ? smooth(sung * 6) : 1;
    return (
      <span className="lyric" style={{ transform: `translateY(${(1 - enter) * 9}px) scale(${style === 10 ? 0.92 + 0.12 * smooth(line) : 1})` }}>
        {style === 19 && <i className="lyric-marker" style={{ width: `${line * 100}%`, background: TINT }} />}
        <span style={look}>{WORDS.join(" ")}</span>
        {style === 12 && <>
          <i className="lyric-trail" style={{ width: `${line * 100}%`, background: TINT }} />
          <i className="lyric-dot" style={{ left: `${line * 100}%`, background: TINT }} />
        </>}
      </span>
    );
  }

  return (
    <span className="lyric" data-spaced={style === 8 || style === 15 || undefined}>
      {words.map((word, index) => {
        const here = index === current && sung <= 1.05;
        const age = smooth(((sung - word.start) * LENGTH) / 3);
        let look: CSSProperties = {};
        switch (style) {
          case 1: look = { color: word.begun ? base : faded(0.36), textShadow: here ? "0 0 8px var(--ink)" : undefined }; break;
          case 4: look = { opacity: age, transform: `translateY(${(1 - age) * 11}px)` }; break;
          case 7: look = { color: word.begun ? base : faded(0.34), textShadow: word.begun ? "0 0 9px color-mix(in srgb, var(--ink) 60%, transparent)" : undefined }; break;
          case 8: look = here ? { background: "#ff8a3d", color: "#1d0d02" } : { color: faded(0.55) }; break;
          case 9: look = { color: word.begun ? base : faded(0.4), transform: here ? `translateY(${-4.5 * Math.sin(word.part * Math.PI)}px)` : undefined }; break;
          case 11: look = here ? { transform: "scale(1.14)" } : { color: faded(0.34) }; break;
          case 13: look = { opacity: age, transform: `translateX(${(1 - age) * 12}px)` }; break;
          case 14: look = here ? {} : { color: faded(0.45), filter: "blur(1.1px)" }; break;
          case 15: look = here ? { background: faded(0.2), boxShadow: `inset 0 0 0 .75px ${faded(0.3)}` } : { color: faded(index < current ? 0.64 : 0.44) }; break;
          case 18: look = { opacity: age, transform: `scale(${0.82 + 0.18 * age + 0.1 * Math.sin(age * Math.PI)})` }; break;
        }
        if (style === 17) {
          return <span key={word.text}>{[...word.text].map((letter, place) => {
            const shown = smooth((sung * LENGTH - word.start * LENGTH - place) / 2.5);
            return <span key={place} style={{ opacity: shown, transform: `translateY(${(1 - shown) * 4}px)` }}>{letter}</span>;
          })}</span>;
        }
        return <span key={word.text} style={look}>{word.text}</span>;
      })}
    </span>
  );
}
