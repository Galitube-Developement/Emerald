// Line-by-line differences between two versions of a note, for settling sync conflicts.
// The same longest-common-subsequence approach as the desktop client's Compare window.

export type Hunk = { same: string[] } | { theirs: string[]; mine: string[] };

export function lineDiff(theirs: string, mine: string): Hunk[] {
  const a = theirs.split("\n");
  const b = mine.split("\n");
  const out: Hunk[] = [];
  const push = (same: string | null, t: string | null, m: string | null) => {
    const last = out[out.length - 1];
    if (same !== null) {
      if (last && "same" in last) last.same.push(same);
      else out.push({ same: [same] });
    } else if (last && "theirs" in last) {
      if (t !== null) last.theirs.push(t);
      if (m !== null) last.mine.push(m);
    } else {
      out.push({ theirs: t === null ? [] : [t], mine: m === null ? [] : [m] });
    }
  };
  // Very long notes are compared as one changed block rather than slowly.
  if (a.length * b.length > 4_000_000) return [{ theirs: a, mine: b }];
  const w = b.length + 1;
  const lcs = new Uint32Array((a.length + 1) * w);
  for (let i = a.length - 1; i >= 0; i--)
    for (let j = b.length - 1; j >= 0; j--)
      lcs[i * w + j] = a[i] === b[j] ? lcs[(i + 1) * w + j + 1] + 1 : Math.max(lcs[(i + 1) * w + j], lcs[i * w + j + 1]);
  let i = 0;
  let j = 0;
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      push(a[i], null, null);
      i++;
      j++;
    } else if (j < b.length && (i === a.length || lcs[i * w + j + 1] >= lcs[(i + 1) * w + j])) {
      push(null, null, b[j++]);
    } else {
      push(null, a[i++], null);
    }
  }
  return out;
}
