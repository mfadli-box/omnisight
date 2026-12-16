import "@fontsource-variable/inter";
import "./globals.css";
import { ThemeProvider } from "@/components/theme-provider";

export const metadata = { title: "OmniSight", description: "Infrastructure intelligence" };

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return <html lang="id" suppressHydrationWarning><body><ThemeProvider>{children}</ThemeProvider></body></html>;
}
