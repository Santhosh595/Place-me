import { SpeederLoader } from "@/components/ui/speeder-loader";

export default function Loading() {
  return (
    <div className="grid min-h-[60vh] place-items-center" aria-busy="true">
      <SpeederLoader label="Loading this surface" />
    </div>
  );
}
