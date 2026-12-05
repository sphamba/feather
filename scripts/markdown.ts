import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

/** Converts the Markdown subset of the specification to HTML: headings, paragraphs, flat lists, tables, code blocks, inline code, links, emphasis and images. */

const escape = (text: string) =>
  text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')

/** The GitHub heading anchor. */
export const slug = (text: string) =>
  text
    .toLowerCase()
    .replace(/[^\p{L}\p{N} _-]/gu, '')
    .replace(/ /g, '-')

const plain = (text: string) => text.replace(/[`*]|\[|\]\([^)]*\)/g, '')

function inline(text: string, link: (href: string) => string) {
  const codes: string[] = []
  return escape(text)
    .replace(/`([^`]+)`/g, (_, code: string) => `\uE000${codes.push(code) - 1}\uE000`)
    .replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_, label: string, href: string) => {
      const url = link(href.replace(/&amp;/g, '&'))
      return `<a href="${escape(url)}"${url.startsWith('http') ? ' rel="noopener"' : ''}>${label}</a>`
    })
    .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
    .replace(/(^|[^\w*])\*([^*]+)\*/g, '$1<em>$2</em>')
    .replace(/\uE000(\d+)\uE000/g, (_, i: string) => `<code>${codes[Number(i)]}</code>`)
}

const cells = (row: string) =>
  row
    .trim()
    .replace(/^\||\|$/g, '')
    .split('|')
    .map((cell) => cell.trim())

export interface Heading {
  level: number
  id: string
  text: string
}

/**
 * `file` is the Markdown path. A relative link goes to `repo` + the path of the target.
 * An image with an SVG file shows the SVG inline, so that it uses the page font.
 */
export function markdown(file: string, repo: string) {
  const root = dirname(file)
  const link = (href: string) =>
    /^(#|[a-z]+:)/.test(href) ? href : `${repo}/${join(root, href).replace(/\\/g, '/')}`
  const lines = readFileSync(file, 'utf8').split('\n')
  const out: string[] = []
  const headings: Heading[] = []
  const text = (value: string) => inline(value, link)
  for (let i = 0; i < lines.length;) {
    const line = lines[i]!
    const heading = /^(#{1,6}) (.*)/.exec(line)
    const image = /^!\[([^\]]*)\]\(([^)]+\.svg)\)$/.exec(line.trim())
    if (!line.trim()) i++
    else if (heading) {
      const [, marks, title] = heading as unknown as [string, string, string]
      const id = slug(plain(title))
      headings.push({ level: marks.length, id, text: plain(title) })
      out.push(`<h${marks.length} id="${id}">${text(title)}</h${marks.length}>`)
      i++
    } else if (line.startsWith('```')) {
      const end = lines.indexOf('```', i + 1)
      const lang = line.slice(3).trim()
      out.push(
        `<pre><code${lang ? ` class="language-${lang}"` : ''}>${escape(lines.slice(i + 1, end).join('\n'))}</code></pre>`,
      )
      i = end + 1
    } else if (image) {
      const [, alt, src] = image as unknown as [string, string, string]
      const name = src.replace(/\.svg$/, '')
      const svg = readFileSync(join(root, src), 'utf8')
        .replace(/(id="|url\(#|aria-labelledby=")/g, `$1${name}-`)
        .replace(/<svg /, '<svg class="figure" ')
      out.push(`<figure>${svg}<figcaption>${text(alt)}</figcaption></figure>`)
      i++
    } else if (line.startsWith('|')) {
      const rows: string[] = []
      while (lines[i]?.startsWith('|')) rows.push(lines[i++]!)
      const [head = '', , ...body] = rows
      out.push(
        `<div class="table"><table><thead><tr>${cells(head)
          .map((cell) => `<th>${text(cell)}</th>`)
          .join('')}</tr></thead><tbody>${body
          .map(
            (row) =>
              `<tr>${cells(row)
                .map((cell) => `<td>${text(cell)}</td>`)
                .join('')}</tr>`,
          )
          .join('')}</tbody></table></div>`,
      )
    } else if (/^(- |\d+\. )/.test(line)) {
      const ordered = /^\d/.test(line)
      const items: string[] = []
      while (lines[i]?.trim() && (/^(- |\d+\. )/.test(lines[i]!) || /^\s/.test(lines[i]!))) {
        const item = lines[i++]!
        if (/^(- |\d+\. )/.test(item)) items.push(item.replace(/^(- |\d+\. )/, ''))
        else items[items.length - 1] += ` ${item.trim()}`
      }
      const tag = ordered ? 'ol' : 'ul'
      out.push(`<${tag}>${items.map((item) => `<li>${text(item)}</li>`).join('')}</${tag}>`)
    } else {
      const paragraph: string[] = []
      while (lines[i]?.trim() && !/^(#|```|\||- |\d+\. |!\[)/.test(lines[i]!))
        paragraph.push(lines[i++]!.trim())
      if (!paragraph.length) paragraph.push(lines[i++]!.trim())
      out.push(`<p>${text(paragraph.join(' '))}</p>`)
    }
  }
  return { html: out.join('\n'), headings }
}

/** A nested list of links to the headings of levels 2 and 3. */
export function contents(headings: Heading[]) {
  let html = ''
  let open = false
  for (const { level, id, text } of headings.filter(
    (heading) => heading.level === 2 || heading.level === 3,
  )) {
    const item = `<li><a href="#${id}">${escape(text)}</a>`
    if (level === 2) {
      html += `${open ? '</ul></li>' : html ? '</li>' : ''}${item}`
      open = false
    } else {
      html += `${open ? '</li>' : '<ul>'}${item}`
      open = true
    }
  }
  return `<ul>${html}${open ? '</li></ul>' : ''}</li></ul>`
}
