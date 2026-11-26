// packages/app-client/src/composables/useMentionMenu.ts
import { computed, getCurrentScope, nextTick, onScopeDispose, ref, watch, type Ref } from 'vue';
import type { FileItem } from '@hilbras/app-core/client';
import type { AppSkill } from '@hilbras/app-core/api';
import { skillIdentity } from '@hilbras/app-core/lib';
import type { AttachmentEntry } from '@hilbras/app-composer/features/attachment';
import { sessionMentionPath } from '@hilbras/app-composer/model';
import type { TextFieldLike } from '@hilbras/app-composer/editor';
import type { SessionMentionCandidate } from '../lib/sessionReferences';

/** One row of the mention menu: a file/folder from the daemon search, a skill
 *  from the session's skill list, a composer attachment, a browser capture, or
 *  a session (the latter only inside the session submenu). */
export interface AttachmentMentionCandidate {
  entry: AttachmentEntry;
  label: string;
}

export interface BrowserMentionCandidate {
  captureId: string;
  label: string;
  title: string;
  url: string;
  thumbnail?: string;
}

export type MentionItem =
  | { kind: 'browser'; browser: BrowserMentionCandidate }
  | {
      kind: 'attachment';
      attachment: AttachmentMentionCandidate;
      /** Matched-character positions into the attachment LABEL. */
      labelMatchPositions?: number[];
      /** Matched-character positions into the underlying attachment NAME. */
      nameMatchPositions?: number[];
    }
  | { kind: 'file' | 'folder'; file: FileItem }
  | {
      kind: 'skill';
      skill: AppSkill;
      /** Matched-character positions into the skill NAME (drives the same
       *  row highlighting as file match_positions). One contiguous run for
       *  exact/prefix/substring hits; scattered positions for a subsequence
       *  hit (e.g. 'larkim' → 'lark-im'). */
      matchPositions?: number[];
    }
  | { kind: 'session-group' }
  | {
      kind: 'session';
      session: SessionMentionCandidate;
      /** Matched-character positions into the session TITLE. */
      matchPositions?: number[];
    };

/** The payload handed to the editor for pill insertion. */
export type MentionEntry =
  | { kind: 'browser'; captureId: string; name: string }
  | {
      kind: 'attachment';
      attId: string;
      name: string;
      attachmentKind: AttachmentEntry['kind'];
    }
  | { kind: 'file' | 'folder'; path: string; name: string }
  | { kind: 'skill'; name: string; path: string }
  | { kind: 'session'; name: string; path: string };

export interface FileSearchOptions {
  signal?: AbortSignal;
  root?: string;
}

export type FileSearch = (
  query: string,
  options?: FileSearchOptions,
) => Promise<FileItem[]>;

export type SessionSearch = (
  query: string,
  options: { signal: AbortSignal },
) => Promise<SessionMentionCandidate[]>;

export interface MentionMenuDeps {
  /** The live composer text — the @token is read from it and rewritten on select. */
  text: Ref<string>;
  /** The editing surface, used to read the caret and place it after insertion. */
  editorRef: Ref<TextFieldLike | null>;
  /** File search for the @-query (getter; undefined disables file rows). */
  searchFiles: () => FileSearch | undefined;
  /** Session skills for the @-query (getter; undefined/omitted disables
   *  skill rows — the web textarea doesn't offer skills). */
  skills?: () => AppSkill[];
  /** Composer attachments that can be @-mentioned. */
  attachments?: () => AttachmentMentionCandidate[];
  /** Browser captures that can be @-mentioned. */
  browsers?: () => BrowserMentionCandidate[];
  /** Session candidates for the @-query (getter; undefined disables the
   *  session group/submenu). */
  sessions?: () => SessionMentionCandidate[];
  /** Remote session search (daemon-side; omitted keeps the session submenu
   *  limited to the locally loaded candidates). */
  searchSessions?: SessionSearch;
  /**
   * Pill-capable insertion (the desktop ProseMirror editor). When provided,
   * selection of every pill kind goes through it; when absent, selection falls
   * back to replacing the @token with the plain path text (legacy textarea
   * behavior; non-file kinds are never offered then anyway).
   */
  insertMention?: (entry: MentionEntry, range: { start: number; end: number }) => void;
  /** Typeahead completion for plain file/folder/skill names (Tab). */
  completeMention?: (text: string, range: { start: number; end: number }) => void;
}

interface MentionToken {
  token: string;
  start: number;
  end: number;
}

/** Lowercase a skill name while keeping, for every UTF-16 unit of the
 *  lowered text, the original-name unit it derives from. The lowered text is
 *  the WHOLE-STRING toLowerCase() — per-code-point lowering would miss
 *  context-sensitive mappings (the final sigma: 'ΟΣ' must fold to 'ος', not
 *  'οσ'). Case-folding can also EXPAND a character ('İ' → 'i̇'), so
 *  lowered-text indices are not original coordinates either; the map is
 *  built by walking each original character's lowered width (context-
 *  sensitive variants like σ/ς occupy the same width, so the walk stays
 *  aligned). */
function lowerWithMap(name: string): { lower: string; map: number[] } {
  const lower = name.toLowerCase();
  const map: number[] = [];
  let unit = 0;
  for (const ch of name) {
    const width = ch.toLowerCase().length;
    // An expanded character's lowered units all map to its FIRST original
    // unit — the original character is indivisible for highlighting.
    for (let i = 0; i < width; i++) map.push(unit + Math.min(i, ch.length - 1));
    unit += ch.length;
  }
  return { lower, map };
}

/** Ordered-character (fuzzy) match positions: every character of `query`
 *  appears in `name` in order, not necessarily adjacent — immune to
 *  separators, so 'larkim' matches 'lark-im'. Null when it doesn't.
 *  `for...of` iterates code points but indexOf speaks UTF-16 units, so each
 *  hit records the character's FULL UTF-16 span — a surrogate pair (emoji
 *  are legal in skill names per the wire spec) must never be split across a
 *  hit/plain boundary when mentionMatchSpans slices by these positions. */
function subsequencePositions(nameLower: string, queryLower: string): number[] | null {
  const positions: number[] = [];
  let idx = 0;
  for (const ch of queryLower) {
    const found = nameLower.indexOf(ch, idx);
    if (found < 0) return null;
    for (let unit = 0; unit < ch.length; unit++) positions.push(found + unit);
    idx = found + ch.length;
  }
  return positions;
}

/** Skill match strength against the token (both already lowercased): exact >
 *  prefix > substring > subsequence (the last only for tokens of 3+ USER
 *  characters — counted in code points, not UTF-16 units, so '🍱a' is two —
 *  because with one or two characters every name subsequence-matches, which
 *  is pure noise). 0 when the name doesn't match at all. */
function skillMatchTier(nameLower: string, tokenLower: string): 4 | 3 | 2 | 1 | 0 {
  if (nameLower === tokenLower) return 4;
  if (nameLower.startsWith(tokenLower)) return 3;
  if (nameLower.includes(tokenLower)) return 2;
  if ([...tokenLower].length >= 3 && subsequencePositions(nameLower, tokenLower) !== null) return 1;
  return 0;
}

/** Matching skills with their match tier and matched-name positions (in
 *  ORIGINAL-name UTF-16 coordinates, mapped back through lowerWithMap), in
 *  the skill list's original order — the merged ranking buckets by tier
 *  afterwards anyway. Exact/prefix/substring hits are one contiguous run; a
 *  subsequence hit carries its scattered positions. */
function rankSkills(skills: AppSkill[], token: string): Array<{ skill: AppSkill; tier: 1 | 2 | 3 | 4; positions: number[] }> {
  const q = token.toLowerCase();
  const out: Array<{ skill: AppSkill; tier: 1 | 2 | 3 | 4; positions: number[] }> = [];
  for (const skill of skills) {
    const { lower, map } = lowerWithMap(skill.name);
    const tier = skillMatchTier(lower, q);
    if (tier === 0) continue;
    const loweredPositions =
      tier >= 2
        ? Array.from({ length: q.length }, (_, i) => lower.indexOf(q) + i)
        : subsequencePositions(lower, q)!;
    out.push({ skill, tier, positions: loweredPositions.map((i) => map[i]!) });
  }
  return out;
}

/** File match strength: a substring-or-better hit on the basename is STRONG;
 *  a bare subsequence (fs:suggest's weakest tier) is WEAK. Path-mode queries
 *  (containing '/') are always strong — the user is deliberately navigating
 *  directories. Classified client-side because the two daemon endpoints'
 *  scores are not comparable (fs:search scores every subsequence ~1.0). */
function fileIsStrong(file: FileItem, tokenLower: string): boolean {
  if (tokenLower.includes('/')) return true;
  return file.name.toLowerCase().includes(tokenLower);
}

/** Folder detection: the daemon's explicit kind first, trailing slash as the
 *  fallback (the web textarea path may not carry kind). */
function fileKind(file: FileItem): 'file' | 'folder' {
  return file.kind === 'directory' || file.path.endsWith('/') ? 'folder' : 'file';
}

/** Contiguous match positions for a value/token pair, in the value's original
 *  UTF-16 coordinates. Undefined when the token does not occur (the row still
 *  matches through another field). */
function contiguousMatchPositions(value: string, token: string): number[] | undefined {
  if (token.length === 0) return undefined;
  const index = value.toLowerCase().indexOf(token.toLowerCase());
  if (index === -1) return undefined;
  return Array.from({ length: token.length }, (_, offset) => index + offset);
}

function compactSearchValue(value: string): string {
  return value.toLowerCase().replace(/[\s_-]+/g, '');
}

/** Attachment match strength: exact > prefix > substring on either the display
 *  label or the underlying file name, then a separator-insensitive compact
 *  match (so 'screen shot' finds 'screenshot.png'). 0 when nothing matches. */
function attachmentMatchTier(candidate: AttachmentMentionCandidate, token: string): number {
  if (token.length === 0) return 1;
  const query = token.toLowerCase();
  const compactQuery = compactSearchValue(token);
  let tier = 0;
  for (const value of [candidate.label, candidate.entry.name]) {
    const lower = value.toLowerCase();
    if (lower === query) tier = Math.max(tier, 5);
    else if (lower.startsWith(query)) tier = Math.max(tier, 4);
    else if (lower.includes(query)) tier = Math.max(tier, 3);
    else if (compactQuery.length > 0 && compactSearchValue(value).includes(compactQuery)) {
      tier = Math.max(tier, 2);
    }
  }
  return tier;
}

function rankAttachments(
  attachments: readonly AttachmentMentionCandidate[],
  token: string,
): MentionItem[] {
  return attachments
    .map((attachment, index) => ({
      attachment,
      index,
      tier: attachmentMatchTier(attachment, token),
    }))
    .filter(({ tier }) => tier > 0)
    .sort((left, right) => right.tier - left.tier || left.index - right.index)
    .map(({ attachment }) => ({
      kind: 'attachment' as const,
      attachment,
      labelMatchPositions: contiguousMatchPositions(attachment.label, token),
      nameMatchPositions: contiguousMatchPositions(attachment.entry.name, token),
    }));
}

const SESSION_MENU_LIMIT = 50;
const SESSION_SEARCH_DELAY_MS = 150;

function sessionMatchTier(session: SessionMentionCandidate, query: string): number {
  const title = session.title.toLowerCase();
  if (session.id.toLowerCase() === query) return 5;
  if (title.startsWith(query)) return 4;
  if (title.includes(query)) return 3;
  if (session.lastPrompt?.toLowerCase().includes(query) === true) return 2;
  return session.workspaceName?.toLowerCase().includes(query) === true ? 1 : 0;
}

function mergeSessions(
  loaded: readonly SessionMentionCandidate[],
  found: readonly SessionMentionCandidate[],
): SessionMentionCandidate[] {
  const loadedIds = new Set(loaded.map((session) => session.id));
  return [...loaded, ...found.filter((session) => !loadedIds.has(session.id))];
}

function rankSessions(sessions: readonly SessionMentionCandidate[], token: string): MentionItem[] {
  const query = token.toLowerCase();
  return sessions
    .map((session, index) => ({ session, index, tier: sessionMatchTier(session, query) }))
    .filter(({ tier }) => tier > 0)
    .toSorted((left, right) => right.tier - left.tier || left.index - right.index)
    .slice(0, SESSION_MENU_LIMIT)
    .map(({ session }) => ({
      kind: 'session' as const,
      session,
      matchPositions: contiguousMatchPositions(session.title, token),
    }));
}

/**
 * `@` mention menu: token detection, immediate file search (fs:suggest is
 * rg-backed and cheap) + instant local skill filter, keyboard navigation
 * state, and insertion.
 *
 * The composer keeps the keydown orchestration (arrow keys, Enter/Tab, Escape)
 * because it also juggles the slash menu and history recall; this composable
 * owns the menu's open/items/active/loading state and the search/insert logic.
 */
export function useMentionMenu(deps: MentionMenuDeps) {
  const {
    text,
    editorRef,
    searchFiles,
    skills,
    attachments,
    browsers,
    sessions,
    searchSessions,
    insertMention,
    completeMention,
  } = deps;

  // The attachment/browser/session rows are only wired by the rich composer;
  // the plain-textarea caller keeps the original file/skill ranking intact.
  const extendedSources =
    attachments !== undefined ||
    browsers !== undefined ||
    sessions !== undefined ||
    searchSessions !== undefined;

  const open = ref(false);
  const fileItems = ref<FileItem[]>([]);
  /** The token (lowercased) that produced the CURRENT fileItems — classifies
   *  the rows' strong/weak band in the merged ranking. Tracked at apply time
   *  so stale rows keep the band of the query that produced them. */
  const fileQuery = ref('');
  /** The live token, used by the local attachment/browser/session rankings. */
  const query = ref('');
  /** The file rows on screen belong to an OLDER query (a search for the live
   *  token is still pending): the menu keeps them visible but dimmed instead
   *  of flashing an empty "searching" state on every keystroke. Cleared when
   *  fresh results land or the menu closes. */
  const fileStale = ref(false);
  const skillItems = ref<Array<{ skill: AppSkill; tier: 1 | 2 | 3 | 4; positions: number[] }>>([]);
  const active = ref(0);
  const loading = ref(false);
  /** Local rows only join the menu after a live @token enabled them. */
  const localItemsEnabled = ref(false);
  const sessionMenuOpen = ref(false);
  const foundSessions = ref<SessionMentionCandidate[]>([]);
  const sessionSearching = ref(false);
  const attachmentItems = computed<MentionItem[]>(() =>
    localItemsEnabled.value ? rankAttachments(attachments?.() ?? [], query.value) : [],
  );
  const sessionItems = computed<MentionItem[]>(() =>
    localItemsEnabled.value ? rankSessions(mergeSessions(sessions?.() ?? [], foundSessions.value), query.value) : [],
  );
  const menuLoading = computed(() => (sessionMenuOpen.value ? sessionSearching.value : loading.value));

  /** Flat MERGED row list handed to the menu (and to flat-index keyboard
   *  nav) — no sections. Bands, top to bottom: exact skill > prefix skill >
   *  strong file hits (substring-or-better on the basename; path-mode '/'
   *  queries) > substring skill > subsequence skill (≥3-char tokens) > weak
   *  file hits (subsequence only). Within a band, files keep the daemon's
   *  rank and skills keep the list's order.
   *
   *  When the extended sources are wired (the rich composer), rows are grouped
   *  by kind instead — all skills before files when a skill owns the top band,
   *  attachments folded into the file group, media/browser rows first, and the
   *  session group last (or first on a bare @), matching the menu sections. */
  const items = computed<MentionItem[]>(() => {
    if (sessionMenuOpen.value) return sessionItems.value;
    const q = fileQuery.value;
    const strongFiles: MentionItem[] = [];
    const weakFiles: MentionItem[] = [];
    for (const file of fileItems.value) {
      const item: MentionItem = { kind: fileKind(file), file };
      (fileIsStrong(file, q) ? strongFiles : weakFiles).push(item);
    }
    const exactSkills: MentionItem[] = [];
    const prefixSkills: MentionItem[] = [];
    const substringSkills: MentionItem[] = [];
    const subsequenceSkills: MentionItem[] = [];
    for (const { skill, tier, positions } of skillItems.value) {
      const item: MentionItem = { kind: 'skill', skill, matchPositions: positions };
      if (tier === 4) exactSkills.push(item);
      else if (tier === 3) prefixSkills.push(item);
      else if (tier === 2) substringSkills.push(item);
      else subsequenceSkills.push(item);
    }
    const rankedLocalItems = [
      ...exactSkills,
      ...prefixSkills,
      ...strongFiles,
      ...substringSkills,
      ...subsequenceSkills,
      ...weakFiles,
    ];
    const mediaAttachments = attachmentItems.value.filter(
      (item) => item.kind === 'attachment' &&
        (item.attachment.entry.kind === 'image' || item.attachment.entry.kind === 'video'),
    );
    const attachedFiles = attachmentItems.value.filter(
      (item) => item.kind === 'attachment' &&
        item.attachment.entry.kind !== 'image' && item.attachment.entry.kind !== 'video',
    );
    const files = [...attachedFiles, ...strongFiles, ...weakFiles];
    const skillResults = [
      ...exactSkills,
      ...prefixSkills,
      ...substringSkills,
      ...subsequenceSkills,
    ];
    const groupedLocalItems = extendedSources
      ? (attachedFiles.length === 0 && rankedLocalItems[0]?.kind === 'skill'
        ? [...skillResults, ...files]
        : [...files, ...skillResults])
      : rankedLocalItems;
    const browserItems: MentionItem[] = localItemsEnabled.value
      ? (browsers?.() ?? []).filter((browser) => [browser.label, browser.title, browser.url].some((value) => value.toLowerCase().includes(query.value.toLowerCase()))).map((browser) => ({ kind: 'browser', browser }))
      : [];
    const sessionGroup: MentionItem[] = sessionItems.value.length > 0 ? [{ kind: 'session-group' }] : [];
    return query.value === ''
      ? [...mediaAttachments, ...browserItems, ...sessionGroup, ...groupedLocalItems]
      : [...mediaAttachments, ...browserItems, ...groupedLocalItems, ...sessionGroup];
  });

  // Monotonic sequence for file searches: only the newest request may apply
  // results or clear the loading flag. Bumped when a search fires AND the
  // moment the query changes — a re-entered query ('@foo' → '@bar' → '@foo'
  // while the first request is still in flight) leaves an in-flight '@foo'
  // request whose token matches the live one again, and without the
  // change-time bump its stale response would pass the guard before the
  // re-search even fires.
  let searchSeq = 0;
  // The query the current file candidates were derived for. When it changes,
  // the old rows stay on screen marked STALE (dimmed, unselectable) until the
  // new RPC returns. Skills re-filter locally on every update, so they
  // refresh on their own.
  let lastToken: string | null = null;
  // Distinguishes the two open===false states on a live @token: an explicit
  // close (Escape, blur, submit, select — everything routed through close())
  // must stay closed when the async skill list arrives, while a menu still
  // waiting on its in-flight search should refresh its candidates in place.
  // Reset by update() — the next keystroke re-derives the menu from scratch.
  let dismissed = false;

  /** Find the @token under the cursor in the current text value. Returns null if none. */
  function getMentionToken(): MentionToken | null {
    const val = text.value;
    const pos = editorRef.value?.selectionStart ?? val.length;
    // Walk backwards from the cursor to find the start of a @token, but never
    // past the start of the caret's inline run: on the pill editor, a mention
    // atom ends the run, so text belonging to a serialized pill (its Markdown
    // link form has no whitespace) must not swallow the scan — otherwise a
    // '@' typed right after a pill could never open the menu.
    const lowerBound = editorRef.value?.inlineTextRunStart?.() ?? 0;
    let start = pos - 1;
    while (start >= lowerBound && !/\s/.test(val[start]!)) {
      start--;
    }
    start++;
    start = Math.max(start, lowerBound);
    const tokenPart = val.slice(start, pos);
    // Both half-width '@' and full-width '@' (U+FF20, what Chinese IMEs
    // produce) trigger the menu; slice(1) drops either one (both are a
    // single UTF-16 unit).
    if (!tokenPart.startsWith('@') && !tokenPart.startsWith('＠')) return null;
    // The end of the token is where the cursor is (or after the next space).
    return { token: tokenPart.slice(1), start, end: pos };
  }

  /** Identity of a menu row that survives a candidate refresh: kind plus the
   *  stable id of the underlying entity. */
  function itemKey(item: MentionItem): string {
    if (item.kind === 'browser') return `browser:${item.browser.captureId}`;
    if (item.kind === 'attachment') return `attachment:${item.attachment.entry.attId}`;
    if (item.kind === 'session-group') return 'session-group';
    if (item.kind === 'session') return `session:${item.session.id}`;
    return item.kind === 'skill' ? `skill:${skillIdentity(item.skill)}` : `${item.kind}:${item.file.path}`;
  }

  // Distinguishes a highlight the USER placed (arrow keys / hover) from the
  // system default: a user-placed highlight follows its row's identity across
  // async re-rankings (a fresh file landing, a late skill list), while the
  // default simply tracks the top row of the ranking. Composer writes
  // `active` directly for arrows/hover; the sync watcher treats any unguarded
  // write as user navigation.
  let userNavigated = false;
  let activeGuard = false;
  watch(
    active,
    () => {
      if (!activeGuard) userNavigated = true;
    },
    { flush: 'sync' },
  );
  /** Every system-side write to `active` goes through here (guarded). */
  function setActive(index: number): void {
    activeGuard = true;
    active.value = index;
    activeGuard = false;
  }

  /** Mark a highlight as USER-placed and set it. The Composers route arrow
   *  keys and hover through here instead of writing `active` directly: an
   *  arrow press on a single-row menu assigns the same index (0 → 0), which
   *  never fires the watch above — so without this explicit channel the
   *  navigation intent would leave no trace, and the next async re-ranking
   *  would treat the highlight as the system default and move it. */
  function navigate(index: number): void {
    userNavigated = true;
    setActive(index);
  }

  /** Restore the highlight after a re-ranking: a user-placed highlight
   *  follows its row by identity (falling back to the top row when the row
   *  is gone); the default tracks the top row. */
  function restoreActive(key: string | null): void {
    if (key === null || !userNavigated) {
      setActive(0);
      return;
    }
    const idx = items.value.findIndex((item) => itemKey(item) === key);
    setActive(idx === -1 ? 0 : idx);
  }

  /** Replace the file candidates without losing the highlight: async results
   *  arrive while the user may have arrowed onto a row. Records the producing
   *  token for the strong/weak banding. */
  function applyFileItems(next: FileItem[], token: string): void {
    // Capture the highlighted row's identity BEFORE touching fileQuery:
    // writing it re-bands the STALE candidates under the new query, which
    // can reorder the merged list and silently retarget the numeric index.
    const current = items.value[active.value];
    const key = current ? itemKey(current) : null;
    fileStale.value = false;
    fileQuery.value = token.toLowerCase();
    fileItems.value = next;
    restoreActive(key);
  }

  /** Fire the file search and apply results while they still match the live
   *  @token AND are still the newest request (see searchSeq). Every query
   *  fires immediately — fs:suggest is rg-backed and cheap on the local
   *  daemon, so there is no debounce to pace it; superseded in-flight
   *  requests are discarded by the guards instead. */
  async function runSearch(search: FileSearch, token: string): Promise<void> {
    const seq = ++searchSeq;
    const t0 = performance.now();
    loading.value = true;
    open.value = true;
    const stillCurrent = () => {
      const live = getMentionToken();
      return seq === searchSeq && live !== null && live.token === token && open.value;
    };
    try {
      const results = await search(token);
      if (stillCurrent()) applyFileItems(results, token);
    } catch {
      if (stillCurrent()) applyFileItems([], token);
    } finally {
      if (stillCurrent()) {
        // Perf breadcrumb for debugging mention latency (devtools console,
        // verbose level) — deliberately not surfaced in the UI.
        console.debug(`[mention] search "${token}" → ${fileItems.value.length} items in ${Math.round(performance.now() - t0)}ms`);
        loading.value = false;
      }
    }
  }

  let sessionSearchToken: string | null = null;
  let sessionSearchTimer: ReturnType<typeof setTimeout> | undefined;
  let sessionSearchAbort: AbortController | null = null;

  function stopSessionSearch(): void {
    clearTimeout(sessionSearchTimer);
    sessionSearchTimer = undefined;
    sessionSearchAbort?.abort();
    sessionSearchAbort = null;
    sessionSearching.value = false;
  }

  function resetSessionSearch(): void {
    stopSessionSearch();
    sessionSearchToken = null;
    foundSessions.value = [];
  }

  function scheduleSessionSearch(token: string): void {
    if (token === sessionSearchToken) return;
    stopSessionSearch();
    sessionSearchToken = token;
    if (searchSessions === undefined || token === '') {
      foundSessions.value = [];
      return;
    }
    sessionSearching.value = true;
    sessionSearchTimer = setTimeout(() => void runSessionSearch(searchSessions, token), SESSION_SEARCH_DELAY_MS);
  }

  async function runSessionSearch(search: SessionSearch, token: string): Promise<void> {
    sessionSearchTimer = undefined;
    const controller = new AbortController();
    sessionSearchAbort = controller;
    let found: SessionMentionCandidate[];
    try {
      found = await search(token, { signal: controller.signal });
    } catch {
      found = [];
    }
    if (sessionSearchAbort !== controller) return;
    sessionSearchAbort = null;
    sessionSearching.value = false;
    const current = items.value[active.value];
    const key = current ? itemKey(current) : null;
    foundSessions.value = found;
    restoreActive(key);
    if (!dismissed && items.value.length > 0) open.value = true;
  }

  function update(): void {
    const mt = getMentionToken();
    const search = searchFiles();
    // A fresh derivation (a keystroke) re-arms the menu — only close() marks
    // it dismissed. It also re-arms the default highlight: typing is a new
    // intent, so a deliberate navigation from the previous query context no
    // longer applies (an arrow AFTER this re-derivation marks it again).
    dismissed = false;
    userNavigated = false;
    // No @token under the caret — stay closed.
    if (!mt) {
      lastToken = null;
      localItemsEnabled.value = false;
      sessionMenuOpen.value = false;
      query.value = '';
      open.value = false;
      loading.value = false;
      fileStale.value = false;
      resetSessionSearch();
      return;
    }
    const token = mt.token;
    localItemsEnabled.value = true;
    query.value = token;
    scheduleSessionSearch(token);
    // Inside the session submenu the token only re-filters the session rows;
    // file/skill candidates must not replace them until the submenu closes.
    if (sessionMenuOpen.value) {
      setActive(0);
      open.value = true;
      return;
    }
    // The query changed: the old file candidates no longer match, but
    // clearing them flashes an empty "searching" state on every keystroke —
    // keep them on screen, marked STALE (dimmed), until the new results
    // land. Any in-flight search is invalidated NOW (see searchSeq) instead
    // of when the next search fires.
    if (token !== lastToken) {
      if (fileItems.value.length > 0) fileStale.value = true;
      searchSeq += 1;
    }
    lastToken = token;
    // Skills filter locally and instantly — but only once the query has
    // content; a bare '@' shows files only (the full skill list is noise).
    skillItems.value = token.length > 0 ? rankSkills(skills?.() ?? [], token) : [];
    // The default highlight starts on the first row of the merged ranking —
    // whatever band that row belongs to, skill included.
    setActive(0);
    if (!search) {
      fileItems.value = [];
      fileQuery.value = token.toLowerCase();
      loading.value = false;
      fileStale.value = false;
      open.value = items.value.length > 0;
      return;
    }
    if (token.length === 0) {
      // Bare '@': open immediately with the daemon's empty-query listing
      // (workspace root entries), and Esc dismisses.
      void runSearch(search, token);
      return;
    }
    // With local skill/attachment hits the menu opens immediately; the file
    // candidates fill in as soon as the search lands (the list stays visible
    // while searching — superseded in-flight requests are discarded by the
    // searchSeq/stillCurrent guards).
    if (attachmentItems.value.length > 0 || skillItems.value.length > 0) open.value = true;
    void runSearch(search, token);
  }

  /** Re-derive the local skill candidates for the live @token — nothing else.
   *  Unlike update() this touches no open flag and fires no search, so the
   *  skill-list watcher can run it while a file search is still in flight
   *  without reopening (or re-arming) anything. Fresh skill hits can reorder
   *  the merged list (prefix/exact skills join the top bands), so a
   *  user-placed highlight is restored by row identity — otherwise the
   *  numeric index silently retargets a different row and the next Enter
   *  inserts it. */
  function refreshSkillItems(): void {
    const mt = getMentionToken();
    if (!mt) return;
    const current = items.value[active.value];
    const key = current ? itemKey(current) : null;
    skillItems.value = mt.token.length > 0 ? rankSkills(skills?.() ?? [], mt.token) : [];
    restoreActive(key);
  }

  // The session/workspace skill list loads asynchronously. When it arrives
  // (or swaps) while a @token is live, re-derive the skill candidates so they
  // fill in without another keystroke. A dismissed menu (close()) is never
  // revived: the refresh rewrites candidates only, it never touches open.
  // This never writes the watched source — no loop.
  watch(
    () => skills?.(),
    () => {
      if (!dismissed) refreshSkillItems();
    },
  );

  // Attachments and browser captures are reactive lists that can arrive while
  // a @token is live; refresh their rows (and the merged ranking) in place.
  watch(
    () => [attachments?.(), browsers?.()],
    () => {
      if (dismissed) return;
      const mt = getMentionToken();
      if (!mt) return;
      const current = items.value[active.value];
      const key = current ? itemKey(current) : null;
      query.value = mt.token;
      restoreActive(key);
      open.value = sessionMenuOpen.value || items.value.length > 0 || loading.value;
    },
  );

  function openSessionMenu(): void {
    sessionMenuOpen.value = true;
    searchSeq += 1;
    loading.value = false;
    fileStale.value = false;
    userNavigated = false;
    setActive(0);
    open.value = true;
  }

  function leaveSessionMenu(): void {
    if (!sessionMenuOpen.value) return;
    sessionMenuOpen.value = false;
    update();
  }

  function toEntry(item: Exclude<MentionItem, { kind: 'session-group' }>): MentionEntry {
    if (item.kind === 'browser') return { kind: 'browser', captureId: item.browser.captureId, name: item.browser.label };
    if (item.kind === 'session') {
      const path = sessionMentionPath({ workspaceId: item.session.workspaceId, sessionId: item.session.id });
      return { kind: 'session', name: item.session.title, path };
    }
    if (item.kind === 'attachment') {
      return {
        kind: 'attachment',
        attId: item.attachment.entry.attId,
        name: item.attachment.label,
        attachmentKind: item.attachment.entry.kind,
      };
    }
    if (item.kind === 'skill') {
      return { kind: 'skill', name: item.skill.name, path: item.skill.path };
    }
    const path = item.file.path;
    return { kind: fileKind(item.file), path, name: item.file.name || path.split('/').filter(Boolean).pop() || path };
  }

  /** Close the menu. Candidates, the last-token memory and every in-flight
      search are invalidated (the searchSeq bump makes their stillCurrent()
      guard fail): a workspace switch reuses this composable, and without the
      reset an identical '@query' typed in the NEW workspace would look
      unchanged (same token, no seq bump) — re-showing the OLD workspace's
      rows as fresh, selectable results, and letting the old workspace's late
      response pass the stillCurrent() guard. Marks the menu dismissed so the
      skill-list watcher leaves it alone too. */
  function close(): void {
    dismissed = true;
    userNavigated = false;
    open.value = false;
    loading.value = false;
    fileStale.value = false;
    fileItems.value = [];
    fileQuery.value = '';
    query.value = '';
    localItemsEnabled.value = false;
    sessionMenuOpen.value = false;
    skillItems.value = [];
    lastToken = null;
    searchSeq += 1;
    resetSessionSearch();
  }

  function select(item: MentionItem): void {
    const mt = getMentionToken();
    if (!mt) return;
    if (item.kind === 'session-group') {
      openSessionMenu();
      return;
    }
    // A stale file row belongs to an OLDER query — kept visible (dimmed) for
    // orientation only, never selectable: an Enter/Tab/click out of muscle
    // memory would otherwise insert a path unrelated to the live token.
    // Skills, attachments and browser/session rows re-filter locally on every
    // keystroke, so they are never stale.
    if ((item.kind === 'file' || item.kind === 'folder') && fileStale.value) return;
    // Route through close() so the in-flight search is invalidated too: with
    // the token about to be replaced by a pill, its late response must not
    // reopen the menu (its stillCurrent guard never passes again anyway, but
    // close() also clears loading and the candidates synchronously).
    close();
    if (insertMention) {
      insertMention(toEntry(item), { start: mt.start, end: mt.end });
      return;
    }
    // Legacy plain-text path (web textarea — no pill editor, and non-file
    // kinds are never offered there). Replace the @query token with the path.
    if (item.kind !== 'file' && item.kind !== 'folder') return;
    const val = text.value;
    text.value = val.slice(0, mt.start) + item.file.path + val.slice(mt.end);
    void nextTick(() => {
      const el = editorRef.value;
      if (!el) return;
      const newPos = mt.start + item.file.path.length;
      el.setSelectionRange(newPos, newPos);
      el.focus();
    });
  }

  function alreadyCompleted(item: Extract<MentionItem, { kind: 'skill' | 'file' | 'folder' }>, tokenQuery: string): boolean {
    if (item.kind === 'skill') return item.skill.name === tokenQuery;
    const path = item.file.path.replace(/\/+$/, '');
    const query = tokenQuery.replace(/\/+$/, '');
    if (path !== query) return false;
    if (fileKind(item.file) === 'folder') return tokenQuery.endsWith('/');
    return true;
  }

  /** Typeahead completion (Tab): rewrite the @token with the plain skill name
   *  or file/folder path without turning it into a pill. Rows whose names
   *  contain characters that cannot survive as plain text fall back to pill
   *  insertion; non-text kinds always select. */
  function complete(item: MentionItem): void {
    const mt = getMentionToken();
    if (!mt) return;
    if ((item.kind === 'file' || item.kind === 'folder') && fileStale.value) return;
    if (item.kind === 'attachment' || item.kind === 'browser' || item.kind === 'session-group' || item.kind === 'session') {
      select(item);
      return;
    }
    const completion = item.kind === 'skill'
      ? item.skill.name
      : item.file.path.replace(/\/+$/, '') + (fileKind(item.file) === 'folder' ? '/' : '');
    if (/[\s[\]\\]/u.test(completion)) {
      select(item);
      return;
    }
    if (alreadyCompleted(item, mt.token)) return;
    const range = { start: mt.start + 1, end: mt.end };
    if (completeMention) {
      completeMention(completion, range);
      return;
    }
    const val = text.value;
    text.value = val.slice(0, range.start) + completion + val.slice(range.end);
    void nextTick(() => {
      const el = editorRef.value;
      if (el) {
        const newPos = range.start + completion.length;
        el.setSelectionRange(newPos, newPos);
        el.focus();
      }
      update();
    });
  }

  if (getCurrentScope()) {
    onScopeDispose(() => {
      stopSessionSearch();
    });
  }

  return {
    open,
    items,
    fileItems,
    fileStale,
    skillItems,
    active,
    loading: menuLoading,
    sessionMenuOpen,
    update,
    close,
    select,
    complete,
    navigate,
    leaveSessionMenu,
    getToken: getMentionToken,
  };
}