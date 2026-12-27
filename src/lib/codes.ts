// One-time codes: spot the verification code in a text or notification so it can be
// copied in one click. Anchored on wording ("code", "verification", "OTP", …) so phone
// numbers, prices, times and order numbers aren't mistaken for codes.

/**
 * Words that mean "this message carries a code", in English and the iPhone's other major
 * languages. Matched as whole words with Unicode-aware edges (JavaScript's `\b` only knows ASCII,
 * so "código" or "код" would never match). Mirrors `CUE` in `src-tauri/src/codes.rs`.
 */
const CUE_WORDS = [
  // en
  "code", "codes", "passcode", "passcodes", "pass code", "verification", "verify", "otp", "one[- ]time", "one[- ]time password", "2fa", "two[- ]factor",
  "security", "login", "log in", "sign[- ]in", "pin", "authenticat\\p{L}*", "confirm\\p{L}*",
  // es, pt
  "código", "codigo", "verificación", "verificação", "clave", "senha",
  // fr
  "vérification", "vérifier",
  // de
  "bestätigungscode", "sicherheitscode", "anmeldecode", "verifizierungscode", "aktivierungscode", "freischaltcode",
  // it
  "codice", "verifica",
  // nl
  "verificatiecode", "beveiligingscode", "inlogcode", "bevestigingscode",
  // sv, no, da, pl, tr, ru
  "kod", "koden", "kode", "kodu", "kodunuz", "engångskod", "doğrulama", "код", "кода",
  // cs, sk, hu, fi, el
  "kód", "koodi", "koodisi", "κωδικός", "κωδικό",
];
const W = "[\\p{L}\\p{N}_]";
const wholeWord = (words: string[]) => new RegExp(`(?<!${W})(?:${words.join("|")})(?!${W})`, "iu");
const CUE = wholeWord(CUE_WORDS);
/**
 * Cues that are just as common in a mail without a code ("Confirm your booking", "Security update"):
 * enough beside the number itself, not enough in the subject above it. Mirrors `LOOSE` in `codes.rs`.
 */
const LOOSE = new Set([
  "verification", "verify", "one[- ]time", "security", "login", "log in", "sign[- ]in", "authenticat\\p{L}*", "confirm\\p{L}*",
  "verificación", "verificação", "vérification", "vérifier", "verifica", "doğrulama",
]);
const NAMES_A_CODE = wholeWord(CUE_WORDS.filter((w) => !LOOSE.has(w)));
/** Scripts without spaces between words: matched anywhere (ja, zh, ko). */
const CUE_ANYWHERE = /コード|確認コード|認証番号|验证码|驗證碼|校验码|认证码|인증\s?번호|인증\s?코드/u;
/**
 * Arabic and Hebrew join short words to the front of the next ("الرمز" the code, "בקוד" with the
 * code) and Arabic adds "your" at the end ("رمزك"): the cue word with those, still as a whole word,
 * so "רמזי" (a name) or "קודם" ("before") aren't cues. Mirrors `CUE_AFFIXED` in `codes.rs`.
 */
const CUE_AFFIXED = /(?<!\p{L})(?:(?:وال|بال|فال|لل|ال|و|ب|ل|ف)?(?:رمز|رموز)(?:ك|كم|ه)?|[הבלמו]?קוד(?:ים)?)(?!\p{L})/u;

/**
 * Candidate codes: 4–8 digits, optionally split once by a dash or space (482-913), or a
 * provider prefix like G-482913. Not part of a longer number, a price, a time or a phone
 * number. (Chinese texts write "127734,5分钟": the comma there ends the code.)
 */
const CANDIDATE = /(?<![\w$£€#.:/-])(?:[A-Z]{1,3}-)?(\d{3,4}[- ]\d{3,4}|\d{4,8})(?![\w/]|[.:,-]\d(?!\d?分))/g;

/**
 * What's right before or after a number that says it's something else: an order, a zip code, the end
 * of a card, an amount. No "payment is" or "order is": "The code for your payment is 482913".
 * Mirrors `OTHER_BEFORE` and `OTHER_AFTER` in `src-tauri/src/codes.rs`.
 */
const OTHER_BEFORE = new RegExp(`(?<!${W})(?:(?:order|booking|reservation|invoice|ticket|tracking|parcel|case)(?: (?:number|no\\.?|nr\\.?)(?: is)?)?|(?:zip|postal)(?: code)?(?: is)?|ending(?: in| with)?|(?:deposit|payment|purchase|balance|amount|total|refund)(?: of)?|over)\\s$`, "iu");
const OTHER_AFTER = new RegExp(`^\\s?(?:kr|sek|nok|dkk|usd|eur|gbp|inr|pln|czk|zł|kč|dollars?|euros?|pounds?|[$€£₹])(?!${W})`, "iu");

/** A number and nothing else, like the text under a "Verification code" title. */
const ALONE = /^\s*(?:[A-Z]{1,3}-)?(?:\d{3,4}[- ]\d{3,4}|\d{4,8})\.?\s*$/;

/** Phone-number shapes to rule out ("302-555-0173", "(302) 555-0173", "+1 302…"). */
const PHONE = /(\+?\d{1,2}[\s.-]?)?\(?\d{3}\)?[\s.-]\d{3}[\s.-]\d{4}/g;

const cuedBy = (words: RegExp, text: string) => words.test(text) || CUE_ANYWHERE.test(text) || CUE_AFFIXED.test(text);

export interface FoundCode {
  /** What to paste: digits only (separators removed). */
  code: string;
  /** As written in the text, for highlighting. */
  shown: string;
}

/**
 * The one code in `text`, or null. Always needs a cue word: a bare number from a short code is as
 * likely an order number, a price or a time, and a wrong "Copy code" is worse than none.
 */
export function findCode(text: string | null | undefined): FoundCode | null {
  if (!text || !cuedBy(CUE, text)) return null;
  const phones = [...text.matchAll(PHONE)].map((m) => [m.index!, m.index! + m[0].length] as const);
  const inPhone = (i: number) => phones.some(([a, b]) => i >= a && i < b);
  const found: FoundCode[] = [];
  for (const m of text.matchAll(CANDIDATE)) {
    if (inPhone(m.index!)) continue;
    if (OTHER_BEFORE.test(text.slice(0, m.index)) || OTHER_AFTER.test(text.slice(m.index! + m[0].length))) continue;
    const digits = m[1].replace(/[- ]/g, "");
    if (digits.length < 4 || digits.length > 8) continue;
    // A bare year in prose ("since 2019") isn't a code.
    if (digits.length === 4 && /^(19|20)\d\d$/.test(digits) && !/code|pin/i.test(text)) continue;
    found.push({ code: digits, shown: m[0] });
  }
  // Several numbers and nothing to tell them apart: don't guess.
  const distinct = new Set(found.map((f) => f.code));
  return distinct.size === 1 ? found[0] : null;
}

/**
 * The one code in a notification, or null. A mailed code is often only in the subject, which is the
 * subtitle in Mail, Gmail and Outlook. Each part is read on its own first, so the numbers in a mail's
 * text don't hide the code in its subject, and two parts with different codes are no answer. After
 * that the number and its word may be in different parts, but only when it's clear they belong
 * together. Mirrors `code_in` in `src-tauri/src/codes.rs`.
 */
export function codeIn({ title, subtitle, message }: { title: string; subtitle: string; message: string }): FoundCode | null {
  const inText = findCode(message);
  let own = [subtitle, title].map(findCode).filter((f) => f !== null);
  // Beside a code in the subject, a number in a sentence without the word is an address or the like.
  if (inText && (!own.length || message.split(/[.!?\n]/).some((s) => s.includes(inText.shown) && cuedBy(CUE, s)))) own = [inText, ...own];
  if (own.length) return own.every((f) => f.code === own[0].code) ? own[0] : null;
  if (ALONE.test(message) || ALONE.test(subtitle)) return findCode([title, subtitle, message].join("\n"));
  const heading = subtitle || title;
  if (!cuedBy(NAMES_A_CODE, heading)) return null;
  const found = findCode(`${heading}\n${message}`);
  return found && found.code.length >= 6 ? found : null;
}
