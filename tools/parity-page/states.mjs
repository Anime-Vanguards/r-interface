// The states a case on a parity page is in, and every reason a case may give for the last two. This is the one list:
// the collectors name a reason by its key, the pages show its few words, and a key that is not here stops the build. The
// file is the same in r-engine, r-object and r-interface (shared.json).
//
// A close case differs, though too little to tell by eye. It counts in the total and not as a match, so it never raises a share
// either. A collector says which cases are close by a rule its page states, and a site with none doesn't show the state.
//
// A case that isn't measured counts in the total and not as a match, so calling a case "Not measured" never raises a share.
// A case that doesn't apply is outside the total, so each of those reasons names the one tool that may give it.

export const STATES = {
	matches: 'Matches',
	close: 'Close',
	differs: 'Differs',
	notMeasured: 'Not measured',
	notApplicable: "Doesn't apply",
};

// What each state means, in one line for the reader of a page
export const MEANINGS = {
	matches: 'The same as Roblox',
	close: 'Not exact, but hard to tell from Roblox by eye',
	differs: 'Not the same as Roblox',
	notMeasured: 'No accepted Roblox recording to compare with yet, or no test case',
	notApplicable: "Something this tool can't show by its nature; outside the total",
};

export const NOT_MEASURED = {
	'no-recording': 'No recording yet',
	'one-recording': 'Needs a second recording',
	'textures-unconfirmed': 'Textures not confirmed',
	'recordings-disagree': 'Recordings disagree',
	'recording-incomplete': 'Recording incomplete',
	'recording-unclear': 'Recording unclear',
	'recording-stopped': 'Recording stopped early',
	'recording-elsewhere': 'Recording not published',
	'old-source': 'Recording no longer accepted',
	'test-changed': 'Test newer than recording',
	'random-textures': 'Random textures',
	'not-recordable': "Can't be recorded yet",
	'needs-roblox': 'Needs Roblox Studio',
	'needs-font': 'Font missing',
	'no-test': 'No test yet',
};

export const NOT_APPLICABLE = {
	'networking': { engine: 'r-object', text: 'Networking' },
	'physics': { engine: 'r-object', text: 'Physics' },
	'input': { engine: 'r-object', text: 'Input' },
	'interface': { engine: 'r-object', text: 'Interface' },
	'editor': { engine: 'r-object', text: 'Studio editor' },
	'script-value': { engine: 'r-object', text: 'Script value' },
	'localization': { engine: 'r-object', text: 'Translation' },
	'performance-advice': { engine: 'r-object', text: 'Performance advice' },
	'page-text': { engine: 'r-object', text: 'About the page itself' },
	'other-tool': { engine: 'r-interface', text: 'Compared with r-object' },
};

// The words of a reason in one of the two states; an unknown key throws, so a new wording can't slip in
export function reasonText(state, key) {
	const text = state === 'notMeasured' && Object.hasOwn(NOT_MEASURED, key) ? NOT_MEASURED[key]
		: state === 'notApplicable' && Object.hasOwn(NOT_APPLICABLE, key) ? NOT_APPLICABLE[key].text
		: undefined;
	if (text === undefined) throw new Error(`no reason "${key}" for ${STATES[state] ?? state}: choose one from tools/parity-page/states.mjs`);
	return text;
}

// Sentences that every page needing them says the same way
export const COUNTING = "The share is how many cases match, out of all that apply. A case that isn't measured counts in the total and not as a match.";
export const automationNote = (n, total, what) => `${n === total && n > 1 ? `All ${n.toLocaleString('en-US')}` : `${n.toLocaleString('en-US')} of the ${total.toLocaleString('en-US')}`} ${what} here ${n === 1 ? 'uses a recording' : 'use recordings'} made with our own automation tool. It injects code to start and control Roblox Studio, and measures only through documented scripting APIs, ordinary input and screen captures.`;

// A case for a group's `notMeasured` or `notApplicable` list: the case's own fields, its reason by key and, where it helps a
// reader, a longer explanation (`note`)
function apart(state, { name, path, line, url }, reason, note) {
	reasonText(state, reason);
	return { name, reason, ...(note ? { note } : {}), ...(url !== undefined ? { url } : {}), ...(path !== undefined ? { path } : {}), ...(line !== undefined ? { line } : {}) };
}
export const notMeasured = (item, reason, note) => apart('notMeasured', item, reason, note);
export const notApplicable = (item, reason, note) => apart('notApplicable', item, reason, note);

// A test or a source comment names the reason in brackets, "not measured (no-recording)", with an optional explanation after a
// colon. Returns { reason, note } for a text that starts that way, null for any other; a reason that isn't in the list, or none,
// throws.
export function parseNotMeasured(text, where) {
	const m = /^\s*not measured\b\s*(?:\(([^)]*)\))?\s*(?::\s*([\s\S]*))?/i.exec(text ?? '');
	if (!m) return null;
	if (m[1] === undefined || !Object.hasOwn(NOT_MEASURED, m[1])) throw new Error(`${where}: "${String(text).trim().slice(0, 80)}" must read "not measured (<reason>)", with a reason from tools/parity-page/states.mjs`);
	const note = (m[2] ?? '').replace(/\s+/g, ' ').trim();
	return { reason: m[1], ...(note ? { note } : {}) };
}

// The words older pages used for a case that isn't measured, or for a state that has passed. No sentence on a page may say them,
// and no differing case may give one as its reason: it belongs in one of the two lists.
export const OLD_STATES = /\b(?:un(?:measured|scored|tested|decided|settled)|not (?:scored|decided|run here|measured on this page)|no case|no parity case|queued|pending)\b/i;
const OLD_NOTE = /^\s*(?:not (?:measured|scored|decided|run|checked)|un(?:measured|scored|tested|decided)|no (?:parity |test )?case|pending|queued|recorded without|does(?:n't| not) apply)\b/i;
export const hidesState = (note) => OLD_NOTE.test(note);
