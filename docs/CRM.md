# Connect Pickup to your own CRM

Pickup can hand your phone calls to a program on the same PC: who is calling, how the call is going,
and the finished call with your note and the recording. Any program that answers a few web requests
can be that CRM. [`examples/local_crm.py`](../examples/local_crm.py) is a working one in a single
Python file. Start with that, then change it or copy the idea into your own.

## Connect it

1. Start your CRM. It has to listen on this PC only, for example on `http://127.0.0.1:8765`.
2. In Pickup, open **Settings > Calls** and paste that address under **Your CRM**.
3. Pickup asks the CRM for its name. When it says **Connected**, you're done.

Pickup only takes addresses on this PC (`127.0.0.1`, `localhost` or `[::1]`). Calls, names and
recordings never go to another computer from here. What your CRM does with them is up to your CRM.

## What your CRM has to answer

Pickup sends JSON and expects JSON back. Every request has the header `X-Pickup: 1`. Refuse requests
without it, and don't send CORS headers. Then a web page you happen to have open can't talk to your
CRM.

| Request | When | Answer |
| --- | --- | --- |
| `GET /api/ping` | When you connect it, and to see if it's running | `{"name": "My CRM"}` |
| `GET /api/lookup?number=+15555550142` | A call starts | `{"match": {...}}` or `{"match": null}` |
| `GET /api/calls/wanted/<id>` | You press Call [in your CRM](#calling-someone-from-your-crm) | The call, once |
| `PUT /api/calls/<id>/live` | Every 2 seconds during a call, and when it ends | `{}` or a [wish](#asking-pickup-for-something) |
| `PUT /api/calls/<id>/sound` | After a recorded call, before the next request | `200` |
| `PUT /api/calls/<id>` | After every call | `200` once it's saved |
| `POST /api/open` | You press **Open in CRM** | `200`, and your CRM shows that person |

`<id>` is a UUID. It stays the same for one call, so a repeated request replaces the earlier one.

### Looking up a number

```json
{ "match": { "kind": "contact", "name": "Dana Reyes", "company": "Riverside Bar" } }
```

`kind` is `contact` for a person. Use anything else, such as `company`, when you only know the
business. `company` can be left out. The number is written the way the iPhone gave it, usually with
`+` and the country code.

### During a call

```json
{
  "state": "talking",
  "direction": "in",
  "number": "+15555550142",
  "name": "Dana Reyes",
  "connected_at": "2027-01-12T15:04:05Z",
  "recording": true,
  "asks_to_record": false,
  "muted": false,
  "sound_on": "laptop",
  "me_seconds": 41.2,
  "them_seconds": 63.8,
  "level_me": 0.4,
  "level_them": 0.0,
  "sound_so_far": "C:\\Users\\you\\AppData\\Local\\...\\sound.flac.part",
  "reason": null
}
```

- `state` is `ringing`, `dialing`, `talking` or `ended`.
- `number` and `name` are `null` for a hidden caller. `connected_at` is `null` until someone picks up.
- `asks_to_record` is `true` while Pickup asks whether to record this call. Your page can ask the same and answer
  with `"record"` or `"dont_record"`. An answer in one place takes the question away in both.
- `sound_on` is `laptop` or `phone`, `muted` whether they can't hear you.
- `me_seconds` and `them_seconds` say how long each side has talked. `level_me` and `level_them` go
  from 0 to 1. All four are `null` while nothing is being recorded.
- `sound_so_far` is the recording while it grows, see [Text while you talk](#text-while-you-talk). It is
  `null` until recording starts.
- `reason` is only there when a call you asked for [wasn't made](#calling-someone-from-your-crm) and there's
  something to do about it.
- If the updates stop for 10 seconds without an `ended`, Pickup was closed or lost the phone.

### The finished call

```json
{
  "direction": "in",
  "number": "+15555550142",
  "name": "Dana Reyes",
  "started_at": "2027-01-12T15:03:58Z",
  "ended_at": "2027-01-12T15:09:31Z",
  "answered": true,
  "recorded": true,
  "note": "Wants a table for six"
}
```

- `recorded` is `true` when there is a recording. Most calls have none.
- Only answer `200` when the call is saved. Pickup then deletes its own copy. With any other answer,
  or none, it keeps the call and tries again, also after a restart.
- Answer `409` when the call says `recorded` but you have no sound for it. Pickup sends the sound again.

### The recording

The body of `/sound` is a FLAC file, 16 kHz with two channels. You are on the left, the other person
is on the right, so a program that writes down speech can take one side at a time and never has to
guess who is talking. In the first seconds of a call a little of the other person can be heard on
your side too.

Pickup doesn't write calls down or sum them up. That's for your CRM.
[faster-whisper](https://github.com/SYSTRAN/faster-whisper) does it on your own PC.

### Text while you talk

Your CRM can write a call down while it's still going on. The file in `sound_so_far` grows several times
a second. It is plain sound without a header: 16-bit samples (little endian) at 16 kHz, two channels taking
turns, you first. So 64,000 bytes are one second.

Remember how far you've read. Each time, open the file, read what's new up to a multiple of 4 bytes, and
close it again. When you stop recording the file stops growing, and it goes on in the same file if you
record again. Once the call is over Pickup deletes it, and the finished recording comes through
[`/sound`](#the-recording). Use that one for the text you keep, because both sides are evened out in it.

### Opening a person

`POST /api/open` has `{"number": "+15555550142"}`. Bring your window to the front with that person
on it.

### Asking Pickup for something

The answer to `/live` can have `"want"` in it, for a button in your CRM:

- `"answer"` and `"decline"` are for a call that rings. `"answer"` takes it on the PC. Once somebody took it, here
  or on the iPhone, they do nothing. A call nobody took or moved here stays on the iPhone.
- `"record"` is the same as pressing **Record** in Pickup: a call that rings is answered, its sound comes to the
  PC if it isn't there, and the recording starts. For a call you make it starts when they answer.
- `"dont_record"` is **Not now** when Pickup [asks whether to record](#what-gets-recorded). It doesn't stop a
  recording. `"stop_recording"` does.
- `"mute"` and `"unmute"` say whether they hear you.
- `"sound_to_laptop"` and `"sound_to_phone"` move the call between the PC and the iPhone.
- `"hang_up"` ends the call.

You can repeat a wish in every answer until the next updates show that it happened. Pickup counts it once,
also with another wish in between, until you send the opposite or no wish at all. So an old one never undoes
what somebody pressed in Pickup since. Answering, bringing the sound over and starting to record usually takes
a few seconds, and can take up to 20.

### Calling someone from your CRM

A button in your CRM can have the iPhone call somebody, with the sound on the PC or on the iPhone. Your page
asks which of the two, and then:

1. Make a new UUID and remember the call under it.
2. Open the link `pickup:call?request=<uuid>`. There's nothing else in it.
3. Pickup asks your CRM, and only the one it's connected to, `GET /api/calls/wanted/<uuid>`. Answer `200` with the
   call the first time, and `404` for every other id and every other time:

   ```json
   { "number": "+15555550142", "name": "Dana Reyes", "place": "Riverside Bar", "where": "laptop" }
   ```

   `where` is `laptop` or `phone`. `name` and `place` can be left out.

Pickup then calls at once, without another question. Any web page can open such a link, so the press in your CRM
is what counts: give each id out once, and only for a few seconds. With anything but that `200`, during another
call, or for an emergency number, Pickup calls nobody and says so.

If the iPhone's line is still connecting, Pickup waits up to 15 seconds for it and then gives up. It never calls
later than that. From when it dials you get the usual [updates](#during-a-call), with `"direction": "out"`. If the
call couldn't be made there's one update with the state `ended`, and no finished call after it.

With `"where": "laptop"`, that update has the `reason` `headset` when a Bluetooth headset is connected to the PC and
Windows keeps calls on the iPhone. Pickup sees that before it dials, so nobody was called. Your page can say
"Disconnect your headset, or call on your iPhone", and each new press is a new id. For anything else `reason` is `null`.

To only bring up a number, open a link with the number itself:

```text
pickup:call?number=%2B15555550142&name=Dana%20Reyes&place=Riverside%20Bar
```

Pickup shows a card with that person. It only calls when you press **Call** there.

## What gets recorded

Only the calls you choose. Press **Answer and record** on a call that rings and Pickup answers it, brings its sound
to the PC and records it. Press **Record** during a call and it does the same from there, also when you answered on
the iPhone. On a call you make, it starts when they answer. Without that press nothing is recorded, and no AI tool can start a
recording.

If it's someone in your CRM, or your CRM started the call, Pickup asks once when you're both on: **Record this
call?** Without an answer the question goes away after 20 seconds, and nothing is recorded.

**Record** is there when a CRM is connected and [calls play on your
PC](https://sachdevaethan5-prog.github.io/pickup/docs/calls.html). If the sound can't come to the PC, you talk on
the iPhone and Pickup says that it isn't recording.

## Start the CRM together with a call

Pickup can start your CRM when a call comes in and it isn't running. Put the program and its
arguments, each on its own, in `calls\settings.json` in
`%LOCALAPPDATA%\io.github.sachdevaethan5-prog.pickup`:

```json
{ "crm": ["C:\\Tools\\my-crm\\my-crm.exe", "--in-the-background"] }
```
