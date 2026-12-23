/**
 * One Markdown article and the exact HTML readers get for it. The public page and the admin
 * preview are both tested against this pair, so they cannot drift apart.
 */
export const markdownArticle = `# Cài đặt

Text with **bold**, \`$\` and <mark>marked</mark>.<script>alert(1)</script>

- [x] done

| A | B |
| - | -: |
| 1 | 2 |

\`\`\`ts
const a = 1 < 2;
\`\`\`
`;

export const markdownArticleHtml = `<h1>Cài đặt</h1>
<p>Text with <strong>bold</strong>, <code>$</code> and <mark>marked</mark>.</p>
<ul class="contains-task-list">
<li class="task-list-item"><input type="checkbox" checked disabled> done</li>
</ul>
<table>
<thead>
<tr>
<th>A</th>
<th align="right">B</th>
</tr>
</thead>
<tbody>
<tr>
<td>1</td>
<td align="right">2</td>
</tr>
</tbody>
</table>
<pre><code class="language-ts">const a = 1 &#x3C; 2;
</code></pre>`;
