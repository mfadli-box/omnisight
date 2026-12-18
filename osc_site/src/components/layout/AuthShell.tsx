import { Brand } from "./Brand";
import { ThemeToggle } from "./ThemeToggle";

export function AuthShell({ children }: { children: React.ReactNode }) {
  return <main className="studio-auth-shell">
    <div className="studio-auth-column">
      <header className="studio-auth-header">
        <span className="studio-auth-brand"><Brand /></span>
        <ThemeToggle />
      </header>
      <div className="login-panel">{children}</div>
    </div>
    <aside className="studio-auth-aside" aria-hidden="true">
      <div><div className="studio-auth-symbol"><Brand iconOnly /></div>
        <div className="studio-auth-name">North Axis</div>
        <p>Operasi Infrastruktur dan Pemantauan Layanan.</p>
      </div>
    </aside>
  </main>;
}
