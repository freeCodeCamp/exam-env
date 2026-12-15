import { Channel, invoke } from "@tauri-apps/api/core";

/**
 * Forcefully restarts the app.
 */
export async function restartApp() {
  await invoke("restart_app");
}

export type DownloadProgress =
  | { event: "Started"; data: { contentLength: number | null } }
  | { event: "Progress"; data: { chunkLength: number } }
  | { event: "Finished" };

/**
 * Downloads and installs the update found by `checkForUpdate`.
 *
 * The backend drives the updater and reports its own failures, so a rejection
 * here is an `FCCError` that has already been captured in Sentry - display it,
 * never capture it again.
 */
export async function downloadAndInstallUpdate(
  rid: number,
  onProgress: (percent: number | undefined) => void,
) {
  let downloaded = 0;
  let total: number | null = null;
  const channel = new Channel<DownloadProgress>();
  onProgress(undefined);
  channel.onmessage = (event) => {
    switch (event.event) {
      case "Started":
        total = event.data.contentLength;
        break;
      case "Progress":
        downloaded += event.data.chunkLength;
        if (total) onProgress(Math.min(100, (downloaded / total) * 100));
        break;
      case "Finished":
        onProgress(100);
        break;
    }
  };

  await invoke("download_and_install", { rid, onProgress: channel });
}
