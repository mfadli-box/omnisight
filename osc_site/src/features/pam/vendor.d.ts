declare module "@novnc/novnc" {
 export default class RFB { constructor(target: HTMLElement, channel: WebSocket); scaleViewport: boolean; resizeSession: boolean; disconnect(): void; }
}
declare module "guacamole-common-js" {
 class Parser { oninstruction: ((opcode: string, parameters: string[]) => void) | null; receive(data: string): void; }
 class Client { constructor(tunnel: unknown); connect(): void; disconnect(): void; getDisplay(): { getElement(): HTMLElement }; sendMouseState(state: unknown): void; sendKeyEvent(pressed: number, keysym: number): void; }
 class Mouse { constructor(element: HTMLElement); onmousedown: ((state: unknown) => void) | null; onmouseup: ((state: unknown) => void) | null; onmousemove: ((state: unknown) => void) | null; }
 class Keyboard { constructor(element: HTMLElement); onkeydown: ((keysym: number) => boolean) | null; onkeyup: ((keysym: number) => void) | null; reset(): void; }
 export default Guacamole;
 const Guacamole: { Parser: typeof Parser; Client: typeof Client; Mouse: typeof Mouse; Keyboard: typeof Keyboard };
}
