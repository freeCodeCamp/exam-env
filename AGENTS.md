# AGENTS.md

## Testing the desktop app end to end (Windows)

You can drive the real app (`tauri dev`) from a script without a window ever appearing on the user's screen. The method:

1. Run the app on a separate, invisible Win32 desktop.
2. Turn on the WebView2 DevTools protocol (CDP).
3. Connect with Playwright.

### 1. Point the app at a local API

- In `.env`, set `FREECODECAMP_API=http://localhost:3000` and leave `VITE_MOCK_DATA` unset.
- You need a local freeCodeCamp API and its MongoDB.

To get exam-environment tokens for test users:

1. Insert an `ExamEnvironmentAuthorizationToken` document: `{ userId, expireAt, version: NumberLong('1') }`.
2. Sign `{ examEnvironmentAuthorizationToken: "<document _id>" }` with the API's `JWT_SECRET`, using `jsonwebtoken`.
3. Check the token with `GET /exam-environment/token-meta`, passing it in the `exam-environment-authorization-token` header.

Pick an exam with several generated variants. To exercise the audio player, pick one with audio questions; the English exams have them.

### 2. Launch the app on a hidden desktop

`CreateDesktop` makes a desktop the user never sees. Processes started on it inherit it, so their windows open there. `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` exposes CDP.

```powershell
# launch-hidden.ps1 - prints the PID of the launched process
param([string]$Command, [string]$WorkDir, [string]$DesktopName = "examenvtest")
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public static class HiddenDesktop {
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
  public struct STARTUPINFO { public int cb; public string lpReserved, lpDesktop, lpTitle;
    public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags;
    public short wShowWindow, cbReserved2; public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError; }
  [StructLayout(LayoutKind.Sequential)]
  public struct PROCESS_INFORMATION { public IntPtr hProcess, hThread; public int dwProcessId, dwThreadId; }
  [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
  public static extern IntPtr CreateDesktop(string n, IntPtr d, IntPtr m, int f, uint a, IntPtr s);
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
  public static extern bool CreateProcess(string a, string c, IntPtr pa, IntPtr ta, bool i, uint f,
    IntPtr e, string cwd, ref STARTUPINFO si, out PROCESS_INFORMATION pi);
  public static int Launch(string desktop, string cmd, string cwd) {
    if (CreateDesktop(desktop, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000u, IntPtr.Zero) == IntPtr.Zero)
      throw new Exception("CreateDesktop failed " + Marshal.GetLastWin32Error());
    var si = new STARTUPINFO(); si.cb = Marshal.SizeOf(si); si.lpDesktop = "WinSta0\\" + desktop;
    PROCESS_INFORMATION pi;
    if (!CreateProcess(null, cmd, IntPtr.Zero, IntPtr.Zero, false, 0x08000000u, IntPtr.Zero, cwd, ref si, out pi))
      throw new Exception("CreateProcess failed " + Marshal.GetLastWin32Error());
    return pi.dwProcessId;
  }
}
"@
[HiddenDesktop]::Launch($DesktopName, $Command, $WorkDir)
```

```powershell
.\launch-hidden.ps1 -WorkDir $PWD -Command 'cmd.exe /c set WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333&& bun --bun run tauri dev > tauri.log 2>&1'
```

- The app is ready when `http://127.0.0.1:9333/json/list` lists the page `http://localhost:1420/`.
- A first Rust build can take about 10 minutes; rebuilds are much faster.
- Vite hot-reloads frontend changes. You can switch the frontend files between two versions (e.g. `git checkout <ref> -- <files>`) and run the same script against both without rebuilding Rust. Do not switch branches if `backend/Cargo.toml` differs between them, or `tauri dev` will rebuild Rust.

### 3. Drive it with Playwright over CDP

```js
import { chromium } from "playwright-core";
const browser = await chromium.connectOverCDP("http://127.0.0.1:9333");
const page = browser.contexts()[0].pages()[0];
await page.goto("http://localhost:1420/landing");
await page.locator("#account-token").fill(token);
await page.getByRole("button", { name: "Connect" }).click();
// ...assert on visible text, e.g. page.getByText(/Question \d+ of \d+/)
process.exit(0); // only ends the CDP connection; the app keeps running
```

- Tauri IPC and the `plugin-http` requests do not appear as network traffic in CDP. Assert on what the UI shows instead, and check the database for what the server stored.
- To get page screenshots, use `page.screenshot()`. A desktop capture would not show the hidden desktop.
- To catch races, sample the UI repeatedly (for example every 50 ms for a few seconds) and record each distinct state. A single assertion after a wait can miss a stale render that a refetch later replaces.
- Run the same script against the old code and the fixed code. This shows the bug reproduces before the fix and is gone after it.

### 4. Clean up

- Log out in the app. This removes the token from the OS credential store.
- Stop only the process tree you launched: `taskkill /T /F /PID <pid>`.
- Delete the test attempts, any moderation records, and the tokens you minted.
- `tauri dev` may rewrite line endings in `backend/Cargo.toml`. Restore it with `git checkout -- backend/Cargo.toml` before committing.
