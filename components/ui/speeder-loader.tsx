export function SpeederLoader({ label = "Loading" }: { label?: string }) {
  return (
    <div className="speeder-stage" role="status" aria-live="polite">
      <span className="sr-only">{label}</span>
      <div className="speeder" aria-hidden>
        <span>
          <span />
          <span />
          <span />
          <span />
        </span>
        <div className="base">
          <span />
          <span />
          <span />
          <span />
        </div>
        <div className="face" />
      </div>
      <div className="longfazers" aria-hidden>
        <span />
        <span />
        <span />
        <span />
      </div>
    </div>
  );
}
