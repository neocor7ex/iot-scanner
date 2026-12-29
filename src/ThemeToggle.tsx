import { ReactNode } from "react";
import { tr } from "./i18n";
import { ThemeChoice, useTheme } from "./theme";

const OPTIONS: { id: ThemeChoice; label: () => string; icon: ReactNode }[] = [
  {
    id: "light",
    label: () => tr("Tema terang", "Light theme"),
    icon: (
      <>
        <circle cx="12" cy="12" r="4" />
        <path d="M12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6 7 7M17 17l1.4 1.4M5.6 18.4 7 17M17 7l1.4-1.4" />
      </>
    ),
  },
  {
    id: "dark",
    label: () => tr("Tema gelap", "Dark theme"),
    icon: <path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z" />,
  },
  {
    id: "auto",
    label: () => tr("Tema otomatis, ikut perangkat", "Automatic theme, follows the device"),
    icon: (
      <>
        <circle cx="12" cy="12" r="8" />
        <path d="M12 4a8 8 0 0 1 0 16Z" fill="currentColor" />
      </>
    ),
  },
];

export default function ThemeToggle() {
  const [choice, setChoice] = useTheme();
  return (
    <div className="theme-toggle" role="group" aria-label={tr("Tema warna", "Color theme")}>
      {OPTIONS.map((o) => (
        <button
          key={o.id}
          type="button"
          aria-label={o.label()}
          aria-pressed={choice === o.id}
          title={o.label()}
          onClick={() => setChoice(o.id)}
        >
          <svg
            viewBox="0 0 24 24"
            width="18"
            height="18"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
            aria-hidden="true"
          >
            {o.icon}
          </svg>
        </button>
      ))}
    </div>
  );
}
