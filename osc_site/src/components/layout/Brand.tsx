import Image from "next/image";
import compass from "./nax.png";

export function Brand({ iconOnly = false }: { iconOnly?: boolean }) {
  return <>
    <span className="studio-brand-icon"><Image src={compass} unoptimized alt="" className="size-full rounded-[inherit]" /></span>
    {!iconOnly && <span className="studio-brand-name">North Axis</span>}
  </>;
}
