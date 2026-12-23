import { describe, expect, it } from "vitest";
import { isErrorLogLine } from "@/lib/logs";

describe("lignes d'erreur du journal", () => {
  it("retient les erreurs et exceptions", () => {
    expect(isErrorLogLine("[stdout] [18:54:11] [Render thread/ERROR]: Couldn't load server/00000000/43dddf94")).toBe(true);
    expect(isErrorLogLine("[stdout] java.lang.NullPointerException: Cannot invoke")).toBe(true);
    expect(isErrorLogLine("Caused by: java.net.UnknownHostException: tbnk-smp-com")).toBe(true);
  });

  it("ignore les avertissements stderr de JNA/LWJGL", () => {
    expect(isErrorLogLine("[stderr] WARNING: A restricted method in java.lang.System has been called")).toBe(false);
    expect(isErrorLogLine("[stderr]  WARNING: sun.misc.Unsafe::objectFieldOffset has been called")).toBe(false);
  });

  it("garde les vraies sorties stderr", () => {
    expect(isErrorLogLine("[stderr] #  EXCEPTION_ACCESS_VIOLATION")).toBe(true);
    expect(isErrorLogLine("[stderr] unexpected native failure")).toBe(true);
    expect(isErrorLogLine("[stdout] [18:54:00] [Render thread/INFO]: Sound engine started")).toBe(false);
  });
});
