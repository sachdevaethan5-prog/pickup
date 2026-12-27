import { describe, expect, it } from "vitest";
import { connectHint, isConnectLine, trackLines } from "./playback";

describe("connectHint", () => {
  it("reads the device out of a Spotify Connect artist line", () => {
    expect(connectHint("Listening on Kitchen Echo Dot")).toBe("Kitchen Echo Dot");
    expect(connectHint("  listening on  Living Room TV ")).toBe("Living Room TV");
  });
  it("leaves real artists alone", () => {
    expect(connectHint("Massive Attack")).toBeNull();
    expect(connectHint("Listening On")).toBeNull();
    expect(connectHint(null)).toBeNull();
    expect(connectHint("")).toBeNull();
  });
});

describe("trackLines", () => {
  const connect = { title: "Sweet Music • Voice, Trini Baby", artist: "Listening on Kitchen Echo Dot", album: null };

  it("never shows the Listening on hint as the artist", () => {
    const t = trackLines(connect);
    expect(t.artist).not.toMatch(/listening on/i);
    expect(t).toEqual({ title: "Sweet Music", artist: "Voice, Trini Baby", album: null, hint: "Kitchen Echo Dot" });
  });
  it("hides the artist line when the phone gives nothing but the hint", () => {
    expect(trackLines({ title: "Sweet Music", artist: "Listening on Den", album: null })).toEqual({
      title: "Sweet Music",
      artist: null,
      album: null,
      hint: "Den",
    });
  });
  it("shows ordinary tracks exactly as the phone sent them", () => {
    const np = { title: "A • B", artist: "Massive Attack", album: "Mezzanine" };
    expect(trackLines(np)).toEqual({ ...np, hint: null });
    // Another player's bullet title is its own business.
    expect(trackLines({ ...np, player: "Podcasts" })).toEqual({ ...np, hint: null });
  });
  it("recognises Spotify Connect on an iPhone in another language by its shape", () => {
    for (const artist of ["Écoute sur Cuisine", "Wiedergabe auf Küche", "Escuchando en Salón", "正在 客厅 上收听"]) {
      const np = { title: "Sweet Music • Voice, Trini Baby", artist, album: null, player: "Spotify" };
      expect(isConnectLine(np), artist).toBe(true);
      // The song and artist split out; the device stays unknown (only the English hint names it).
      expect(trackLines(np)).toEqual({ title: "Sweet Music", artist: "Voice, Trini Baby", album: null, hint: null });
    }
  });
  it("keeps a real Spotify artist who is also in the title", () => {
    const np = { title: "Intro • Massive Attack", artist: "Massive Attack", album: null, player: "Spotify" };
    expect(isConnectLine(np)).toBe(false);
    expect(trackLines(np).artist).toBe("Massive Attack");
    expect(isConnectLine({ title: "Teardrop", artist: "Massive Attack", player: "Spotify" })).toBe(false);
  });
});
