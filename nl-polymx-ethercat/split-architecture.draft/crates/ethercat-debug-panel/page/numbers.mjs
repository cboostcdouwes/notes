// How the page says a number, and what it makes of one that is typed or pointed at. Without the
// DOM, so that `node --test` runs it.

const THIN = '\u202f';
const grouped = (text) => text.replace(/,/g, THIN);
// Adding 0 turns a negative zero, which a scale that counts the other way gives, into zero.
export const whole = (number) => grouped((Math.round(number) + 0).toLocaleString('en-US'));
/** An integer of the machine, every digit of it: it has up to 64 bits, and this browser's numbers are exact to 53. */
export const integerText = (integer) => grouped(BigInt(integer).toLocaleString('en-US'));
/** With how many decimals a value of this size is given. */
export const decimalsFor = (size) => (size >= 1000 ? 1 : size >= 10 ? 2 : 3);
/** A measured value; a whole one has no decimals unless it is given them. */
export function measured(number, decimals = Number.isInteger(number) ? 0 : decimalsFor(Math.abs(number))) {
  if (!decimals) return whole(number);
  number += 0;
  return grouped(number.toLocaleString('en-US', { minimumFractionDigits: decimals, maximumFractionDigits: decimals }));
}
/** A number as it was typed, with every decimal. */
export const typed = (number) => (typeof number === 'bigint' ? integerText(number) : Number.isInteger(number) ? whole(number) : String(number));

export function limitsHint(limits) {
  if (!limits || (limits.min === null && limits.max === null)) return null;
  const low = limits.min === null ? '−∞' : measured(limits.min);
  const high = limits.max === null ? '∞' : measured(limits.max);
  return `${low} … ${high}`;
}

/** The number a text gives: of an integer a BigInt, which has all its digits. */
export const numberIn = (text, takes) => (takes === 'integer' ? BigInt(text) : Number(text));

/** Why a text cannot be sent to what takes an `integer` or a `float` within these limits, in words; null when it can. */
export function notSendable(text, takes, { min, max }) {
  if (text === '') return 'type a number first';
  if (takes === 'integer' && !/^-?\d+$/.test(text)) return 'it takes an integer, digits only';
  const number = numberIn(text, takes);
  if (typeof number === 'bigint' && BigInt.asIntN(64, number) !== number) return 'an integer has 64 bits at most';
  if (typeof number === 'number' && !Number.isFinite(number)) return 'that is not a number';
  if ((min !== null && number < min) || (max !== null && number > max)) {
    return `${typed(number)} is outside ${limitsHint({ min, max })}`;
  }
  return null;
}

/** A position along a travel as a round number, as fine as one pixel of the travel tells apart, within the limits. */
export function neat(position, perPixel, limits) {
  const fine = perPixel > 0 && Number.isFinite(perPixel) ? 10 ** Math.floor(Math.log10(perPixel)) : 1;
  // The digits a product of a power of ten leaves behind are cut off.
  const round = Number((Math.round(position / fine) * fine).toPrecision(12));
  return Math.min(limits.max, Math.max(limits.min, round));
}

/** Where a step of the typed size ends, `sign` its direction: its `position`, or `why` there is none.
 *  `from` is where the axis's move ends or where the axis stands, null where that is not known. */
export function step(from, size, sign) {
  const distance = Math.abs(Number(size));
  if (!distance || !Number.isFinite(distance)) return { why: 'type the size of a step first' };
  if (from === null) return { why: 'where the axis is is not known' };
  return { position: from + sign * distance };
}
