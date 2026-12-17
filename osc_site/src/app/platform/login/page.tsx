import { PlatformLogin } from "@/features/platform/PlatformLogin";
import { AuthShell } from "@/components/layout/AuthShell";

export default function Page() {
  return <AuthShell><PlatformLogin /></AuthShell>;
}
