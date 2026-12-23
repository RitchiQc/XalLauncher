/**
 * Ligne d'erreur du journal : erreur/exception réelle, ou sortie `[stderr]` qui n'est
 * pas un simple avertissement (`WARNING:` de JNA/LWJGL sur Java 24+, par exemple).
 */
export function isErrorLogLine(line: string): boolean {
  if (/error|exception|caused by/i.test(line)) {
    return true;
  }
  if (!/\[stderr\]/i.test(line)) {
    return false;
  }
  return !/\[stderr\]\s*WARNING:/i.test(line);
}
