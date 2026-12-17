import { PanelsTopLeft } from "lucide-react";

export function Brand({ iconOnly = false }: { iconOnly?: boolean }) {
  return <>
    <span className="studio-brand-icon"><PanelsTopLeft size={16} aria-hidden="true" /></span>
    {!iconOnly && <span className="studio-brand-name">OmniSight</span>}
  </>;
}
