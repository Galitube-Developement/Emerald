// `- [x] 1. Text` is one task whose text starts with "1.", as on GitHub and in the desktop
// preview. Markdown parsers read the "1." as the start of a numbered list inside the task,
// which put the number on its own line under the checkbox. Escaping the dot (or bracket)
// keeps it plain text. Fenced code is left alone.

const fenceOpen = /^ {0,3}(`{3,}|~{3,})/;
const numberedTask = /^(\s*(?:>\s*)*[-*+]\s+\[[ xX]\]\s+\d{1,9})([.)])(?=\s|$)/;

export function escapeTaskNumbers(src: string): string {
  let fence: string | null = null;
  return src
    .split("\n")
    .map((line) => {
      const f = fenceOpen.exec(line);
      if (fence) {
        if (f && f[1][0] === fence[0] && f[1].length >= fence.length && line.trim() === f[1]) fence = null;
        return line;
      }
      if (f) {
        fence = f[1];
        return line;
      }
      return line.replace(numberedTask, "$1\\$2");
    })
    .join("\n");
}
