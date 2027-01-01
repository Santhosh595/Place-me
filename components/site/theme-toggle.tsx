"use client";

/**
 * Sun/moon theme switch, adapted from the Uiverse.io snippet by Galahhad
 * (classes prefixed pm- to avoid clashing with the app's own .theme-switch).
 * Checked = night (black paper, white chalk). CSS lives in app/globals.css.
 */
export function ThemeToggle({ night, onToggle }: { night: boolean; onToggle: (night: boolean) => void }) {
  return (
    <label className="pm-theme-switch" title={night ? "Switch to paper mode" : "Switch to black mode"}>
      <span className="sr-only">Toggle black and white mode</span>
      <input
        type="checkbox"
        className="pm-theme-switch__checkbox"
        checked={night}
        onChange={(e) => onToggle(e.target.checked)}
        aria-label="Toggle black and white mode"
      />
      <div className="pm-theme-switch__container" aria-hidden>
        <div className="pm-theme-switch__clouds">
          <svg viewBox="0 0 52 28" fill="none" aria-hidden>
            <ellipse cx="14" cy="10" rx="7" ry="3.2" fill="rgba(35,35,31,0.25)" />
            <ellipse cx="38" cy="19" rx="8" ry="3.4" fill="rgba(35,35,31,0.18)" />
          </svg>
        </div>
        <div className="pm-theme-switch__stars-container">
          <svg viewBox="0 0 144 55" fill="none" aria-hidden>
            <path fillRule="evenodd" clipRule="evenodd" d="M135.831 3.00688C135.055 3.85027 134.111 4.29946 133 4.35447C134.111 4.40947 135.055 4.85867 135.831 5.71123C136.607 6.55462 136.996 7.56303 136.996 8.72727C136.996 7.95722 137.172 7.25134 137.525 6.59129C137.886 5.9312 137.379 5.6049 136.996 5.39954C139.598 4.60199 140.268 4.39114 141 4.35447C139.88 4.2903 138.936 3.85027 138.16 3.00688C137.384 2.16348 136.996 1.16425 136.996 0C136.996 1.16425 136.607 2.16348 135.831 3.00688ZM31 23.3545C32.1114 23.2995 33.0551 22.8503 33.8313 22.0069C34.6075 23.0551 35.8864 24.2995 37.5976 23.602C38.2679 23.3911 37.5976 23.602 36.9802 24.0053C36.3716 24.3995 35.8864 24.9312 35.5248 27.7273C37.6075 23.1635 4.38368 34.1635 5.15987 35.0069C5.93605 35.8503 6.87982 36.2903 8 36.3545C7.26792 36.3911 6.5976 36.602 5.98015 37.0053C5.37155 37.3995 4.88644 37.9312 4.52481 38.5913C4.172 39.2513 3.99559 39.9572 3.99559 40.7273C3.99559 39.563 3.6075 38.5546 2.83131 37.7112C2.05513 36.8587 1.11136 36.4095 0 36.3545C1.11136 36.2995 2.05513 35.8503 2.83131 35.0069C3.6075 34.1635 4.38368 34.1635 5.15987 35.0069C5.93605 35.8503 6.87982 36.2903 8 36.3545C7.26792 36.3911 6.5976 36.602 5.98015 37.0053C5.37155 37.3995 4.88644 37.9312 4.52481 38.5913C4.172 39.2513 3.99559 39.9572 3.99559 40.7273C3.99559 39.563 3.6075 38.5546 2.83131 37.7112C2.05513 36.8587 1.11136 36.4095 0 36.3545Z" fill="currentColor" opacity="0.9" />
            <circle cx="118" cy="40" r="2" fill="currentColor" opacity="0.8" />
            <circle cx="70" cy="12" r="1.6" fill="currentColor" opacity="0.7" />
            <circle cx="30" cy="42" r="1.8" fill="currentColor" opacity="0.8" />
          </svg>
        </div>
        <div className="pm-theme-switch__circle-container">
          <div className="pm-theme-switch__sun-moon-container">
            <div className="pm-theme-switch__moon">
              <div className="pm-theme-switch__spot" />
              <div className="pm-theme-switch__spot" />
              <div className="pm-theme-switch__spot" />
            </div>
          </div>
        </div>
      </div>
    </label>
  );
}
