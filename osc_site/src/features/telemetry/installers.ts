export const latestVersion = "A3.6";
export const installers = [
  { platform: "windows", label: "Windows x64", filename: `NorthAxisAgent-${latestVersion}-Setup-Windows-x64.zip`,
    sha256: "426ec607a6261750a681a0cb7fb568d523c13e9e00915f81db4f3c1b11b908ce" },
  { platform: "linux", label: "Linux x64", filename: `NorthAxisAgent-${latestVersion}-Setup-Linux-x64.zip`,
    sha256: "9cc3f497d767f3d556e03554569c47386b27114667d58a11132a3f5ab6db9e95" },
] as const;
