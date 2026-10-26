// SPDX-License-Identifier: GPL-3.0-only
// A small ICU MessageFormat subset shared by every platform:
//   {name}                                    a value
//   {count, plural, one {# file} other {# files}}  English plural rules; =0 and =1 allowed
// One plural per message, so Android can express it as <plurals>.

/**
 * Parts are strings, { type: 'arg', name }, { type: 'count', name } (the # in
 * a plural branch) or { type: 'plural', name, branches }.
 */
export function parseMessage(source, key = 'message') {
  let index = 0;
  const fail = (problem) => { throw new Error(`${key}: ${problem} at ${index} in “${source}”`); };
  function parts(pluralName, closing) {
    const result = [];
    let text = '';
    const flush = () => { if (text) { result.push(text); text = ''; } };
    while (index < source.length) {
      const char = source[index];
      if (char === '}' && closing) { flush(); return result; }
      if (char === '}') fail('unmatched }');
      if (char === '#' && pluralName) { flush(); result.push({ type: 'count', name: pluralName }); index += 1; continue; }
      if (char !== '{') { text += char; index += 1; continue; }
      flush();
      const end = source.slice(index + 1).search(/[,}]/);
      if (end < 0) fail('unclosed {');
      const name = source.slice(index + 1, index + 1 + end).trim();
      if (!/^[a-zA-Z][a-zA-Z0-9]*$/.test(name)) fail(`bad argument name “${name}”`);
      index += 1 + end;
      if (source[index] === '}') { result.push({ type: 'arg', name }); index += 1; continue; }
      const kind = /^,\s*plural\s*,/.exec(source.slice(index));
      if (!kind) fail('only {name} and {name, plural, …} are supported');
      index += kind[0].length;
      const branches = {};
      for (;;) {
        while (/\s/.test(source[index] ?? '')) index += 1;
        if (source[index] === '}') { index += 1; break; }
        const selector = /^(=0|=1|one|other)\s*\{/.exec(source.slice(index));
        if (!selector) fail('plural branches are =0, =1, one and other');
        index += selector[0].length;
        branches[selector[1]] = parts(name, true);
        index += 1;
      }
      if (!branches.other) fail('a plural needs an other branch');
      result.push({ type: 'plural', name, branches });
    }
    if (closing) fail('unclosed branch');
    flush();
    return result;
  }
  const parsed = parts(null, false);
  const plurals = parsed.filter((part) => typeof part !== 'string' && part.type === 'plural');
  if (plurals.length > 1) throw new Error(`${key}: one plural per message`);
  const names = new Map();
  const visit = (list) => list.forEach((part) => {
    if (typeof part === 'string') return;
    if (part.type === 'plural') { names.set(part.name, true); Object.values(part.branches).forEach(visit); }
    else if (!names.has(part.name)) names.set(part.name, part.type === 'count');
  });
  visit(parsed);
  let plural = null;
  if (plurals.length) {
    const at = parsed.indexOf(plurals[0]);
    plural = { name: plurals[0].name, before: parsed.slice(0, at), after: parsed.slice(at + 1), branches: plurals[0].branches };
  }
  return { parts: parsed, arguments: [...names].map(([name, isPlural]) => ({ name, plural: isPlural })), plural };
}
