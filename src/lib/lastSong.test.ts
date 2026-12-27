import { describe, expect, it } from "vitest";
import { readLastSong, restLines } from "./lastSong";

describe("the last song the player saw", () => {
  it("comes back as it was kept", () => {
    const kept = JSON.stringify({ title: "Paper Lanterns", artist: "The Harbor Lights", album: "Low Tide" });
    expect(readLastSong(kept)).toEqual({ title: "Paper Lanterns", artist: "The Harbor Lights", album: "Low Tide" });
    expect(readLastSong(JSON.stringify({ title: "Paper Lanterns" }))).toEqual({ title: "Paper Lanterns", artist: null, album: null });
  });

  it("is nothing when there never was one, or what's kept isn't a song", () => {
    for (const saved of [null, undefined, "", "not json", "null", "[]", JSON.stringify({ artist: "The Harbor Lights" }), JSON.stringify({ title: "  " }), JSON.stringify({ title: 7 })]) {
      expect(readLastSong(saved), String(saved)).toBeNull();
    }
    expect(readLastSong(JSON.stringify({ title: "Paper Lanterns", artist: 3, album: "" }))).toEqual({ title: "Paper Lanterns", artist: null, album: null });
  });
});

describe("the player at rest", () => {
  it("shows the last song", () => {
    expect(restLines({ title: "Paper Lanterns", artist: "The Harbor Lights", album: "Low Tide" })).toEqual({ title: "Paper Lanterns", line: "The Harbor Lights" });
    expect(restLines({ title: "Paper Lanterns", artist: null, album: "Low Tide" }).line).toBe("Low Tide");
    expect(restLines({ title: "Paper Lanterns", artist: null, album: null }).line).toBe("Last played");
  });

  it("says what to do before any song was seen", () => {
    expect(restLines(null)).toEqual({ title: "Nothing playing", line: "Press play to start your music" });
  });
});
