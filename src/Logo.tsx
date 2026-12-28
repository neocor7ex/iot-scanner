/** Logo IoT Scanner: radar dengan node-node perangkat IoT. */
export default function Logo({ size = 44 }: { size?: number }) {
  return (
    <svg
      className="app-logo"
      width={size}
      height={size}
      viewBox="0 0 48 48"
      role="img"
      aria-label="IoT Scanner"
    >
      <defs>
        <linearGradient id="logo-bg" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#1d4ed8" />
          <stop offset="1" stopColor="#06b6d4" />
        </linearGradient>
        <radialGradient id="logo-sweep" cx="24" cy="25" r="17" gradientUnits="userSpaceOnUse">
          <stop offset="0" stopColor="#fff" stopOpacity="0.05" />
          <stop offset="1" stopColor="#fff" stopOpacity="0.55" />
        </radialGradient>
      </defs>
      <rect width="48" height="48" rx="12" fill="url(#logo-bg)" />
      <rect x="0.75" y="0.75" width="46.5" height="46.5" rx="11.25" fill="none" stroke="#fff" strokeOpacity="0.18" strokeWidth="1.5" />
      <circle cx="24" cy="25" r="17" fill="none" stroke="#fff" strokeOpacity="0.35" strokeWidth="1.4" />
      <circle cx="24" cy="25" r="10.5" fill="none" stroke="#fff" strokeOpacity="0.35" strokeWidth="1.4" strokeDasharray="2.5 2.5" />
      <g className="logo-sweep">
        <path d="M24 25 L24 8 A17 17 0 0 1 38.72 16.5 Z" fill="url(#logo-sweep)" />
        <line x1="24" y1="25" x2="24" y2="8" stroke="#fff" strokeWidth="1.6" strokeLinecap="round" />
      </g>
      <g stroke="#fff" strokeOpacity="0.6" strokeWidth="1.1">
        <line x1="24" y1="25" x2="34" y2="32" />
        <line x1="24" y1="25" x2="14.5" y2="30.5" />
        <line x1="24" y1="25" x2="32.5" y2="17" />
      </g>
      <g fill="#fff">
        <circle className="logo-node" cx="34" cy="32" r="2.5" />
        <circle className="logo-node n2" cx="14.5" cy="30.5" r="2.1" />
        <circle className="logo-node n3" cx="32.5" cy="17" r="2.3" />
      </g>
      <circle cx="24" cy="25" r="3.4" fill="#fff" />
      <circle cx="24" cy="25" r="1.4" fill="#1d4ed8" />
    </svg>
  );
}
