import { KeyboardEvent, ReactNode, useEffect, useRef, useState } from "react";
import { Lang, setLang, tr, useLang } from "./i18n";

// SVG, bukan emoji: Windows tidak menggambar emoji bendera.
const LANGS: { id: Lang; name: string; flag: ReactNode }[] = [
  {
    id: "id",
    name: "Bahasa Indonesia",
    flag: (
      <svg className="flag" viewBox="0 0 60 40" aria-hidden="true">
        <path fill="#fff" d="M0 0h60v40H0z" />
        <path fill="#ce1126" d="M0 0h60v20H0z" />
      </svg>
    ),
  },
  {
    id: "en",
    name: "English",
    flag: (
      <svg className="flag" viewBox="0 0 60 30" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
        <clipPath id="uk-diagonals">
          <path d="M30 15h30v15zv15H0zH0V0zV0h30z" />
        </clipPath>
        <path fill="#012169" d="M0 0h60v30H0z" />
        <path stroke="#fff" strokeWidth="6" d="M0 0l60 30M60 0L0 30" />
        <path stroke="#c8102e" strokeWidth="4" clipPath="url(#uk-diagonals)" d="M0 0l60 30M60 0L0 30" />
        <path stroke="#fff" strokeWidth="10" d="M30 0v30M0 15h60" />
        <path stroke="#c8102e" strokeWidth="6" d="M30 0v30M0 15h60" />
      </svg>
    ),
  },
];

export default function LanguageMenu() {
  const lang = useLang();
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const items = () => [...(root.current?.querySelectorAll<HTMLButtonElement>("[role=menuitemradio]") ?? [])];

  useEffect(() => {
    if (!open) return;
    items()[LANGS.findIndex((l) => l.id === lang)]?.focus();
    const outside = (e: PointerEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);

  const close = () => {
    setOpen(false);
    trigger.current?.focus();
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (!open) return;
    if (e.key === "Escape") {
      close();
    } else if (e.key === "Tab") {
      setOpen(false);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const all = items();
      const step = e.key === "ArrowDown" ? 1 : -1;
      const at = all.indexOf(document.activeElement as HTMLButtonElement);
      all[(at + step + all.length) % all.length]?.focus();
    }
  };

  const label = tr("Pilih bahasa", "Choose language");
  return (
    <div className="lang-menu" ref={root} onKeyDown={onKeyDown}>
      <button
        ref={trigger}
        type="button"
        className="icon-btn"
        aria-label={label}
        title={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <svg
          viewBox="0 0 24 24"
          width="20"
          height="20"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.8"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
        >
          <circle cx="12" cy="12" r="9" />
          <path d="M3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9s1.3-6.4 3.8-9Z" />
        </svg>
      </button>
      {open && (
        <div className="lang-list" role="menu" aria-label={label}>
          {LANGS.map((l) => (
            <button
              key={l.id}
              type="button"
              role="menuitemradio"
              aria-checked={l.id === lang}
              lang={l.id}
              onClick={() => {
                setLang(l.id);
                close();
              }}
            >
              {l.flag}
              <span>{l.name}</span>
              <span className="lang-check" aria-hidden="true">
                {l.id === lang ? "✓" : ""}
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
