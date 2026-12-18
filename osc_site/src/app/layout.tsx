import "@fontsource-variable/geist";
import "./globals.css";
import "./studio-admin.css";
import { ThemeProvider } from "@/components/theme-provider";

export const metadata = { title: "North Axis", description: "Infrastructure intelligence" };

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return <html lang="id" suppressHydrationWarning><body><ThemeProvider>{children}</ThemeProvider></body></html>;
}
