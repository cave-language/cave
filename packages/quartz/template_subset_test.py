#!/usr/bin/env python3
"""Executable specification of a proposed confined template subset, not a renderer API."""
import unittest


class TemplateError(ValueError):
    pass


def render(template, values, limit):
    """Reference model: deliberately tiny grammar; bounds count UTF-8 bytes."""
    if limit < 0 or limit > 2_147_483_647:
        raise TemplateError('invalid limit')
    output = bytearray()
    stack = []
    i = 0

    def append(data):
        if len(data) > limit - len(output):
            raise TemplateError('output limit')
        output.extend(data)

    while i < len(template):
        if template.startswith('{{', i):
            end = template.find('}}', i + 2)
            if end < 0:
                raise TemplateError('unclosed interpolation')
            name = template[i + 2:end]
            if not name or not name.isascii() or not name[0].isalpha() or not all(
                c.isalnum() or c == '_' for c in name
            ):
                raise TemplateError('invalid name')
            if name not in values:
                raise TemplateError('missing value')
            value = values[name]
            for c in value:
                append({'&': b'&amp;', '<': b'&lt;', '>': b'&gt;',
                        '"': b'&quot;', "'": b'&#39;', '\0': b'\xef\xbf\xbd'}.get(c, c.encode('utf-8')))
            i = end + 2
        elif template[i] == '<':
            end = template.find('>', i + 1)
            if end < 0:
                raise TemplateError('unclosed tag')
            tag = template[i:end + 1]
            if tag in ('<p>', '<span>', '<div>'):
                stack.append(tag[1:-1])
            elif tag in ('</p>', '</span>', '</div>'):
                if not stack or stack.pop() != tag[2:-1]:
                    raise TemplateError('mismatched tag')
            else:
                raise TemplateError('unsupported tag or attribute')
            append(tag.encode())
            i = end + 1
        elif template[i] in '{}>':
            raise TemplateError('unexpected delimiter')
        else:
            append(template[i].encode('utf-8'))
            i += 1
    if stack:
        raise TemplateError('unclosed tag')
    return bytes(output)


class Acceptance(unittest.TestCase):
    def test_text_escaping(self):
        self.assertEqual(render('<p>{{x}}</p>', {'x': '&<>"\'\0é'}, 100),
                         b'<p>&amp;&lt;&gt;&quot;&#39;\xef\xbf\xbd\xc3\xa9</p>')
        self.assertEqual(render('<div>{{x}}{{x}}</div>', {'x': '&amp;'}, 100),
                         b'<div>&amp;amp;&amp;amp;</div>')

    def test_attributes_and_unsafe_contexts_rejected(self):
        for template in ('<p title="{{x}}">x</p>', '<p title="fixed">x</p>',
                         '<script>{{x}}</script>', '<!--{{x}}-->', '<a href="{{x}}">x</a>'):
            with self.subTest(template=template), self.assertRaises(TemplateError):
                render(template, {'x': 'x'}, 100)

    def test_malformed_and_missing(self):
        for template in ('{{x', '{{{x}}}', '{{}}', '{{x.y}}', '{{x}}}',
                         '<p>{{x}}</div>', '<p>', '</p>', '<p', '{{missing}}'):
            with self.subTest(template=template), self.assertRaises(TemplateError):
                render(template, {'x': 'x'}, 100)

    def test_byte_limit(self):
        self.assertEqual(render('<p>{{x}}</p>', {'x': '"'}, 13), b'<p>&quot;</p>')
        with self.assertRaises(TemplateError):
            render('<p>{{x}}</p>', {'x': '"'}, 12)
        self.assertEqual(render('{{x}}', {'x': 'é'}, 2), b'\xc3\xa9')
        with self.assertRaises(TemplateError):
            render('{{x}}', {'x': 'é'}, 1)
        for limit in (-1, 2_147_483_648):
            with self.assertRaises(TemplateError):
                render('', {}, limit)

    def test_literal_multibyte_limit(self):
        self.assertEqual(render('abcé', {}, 5), b'abc\xc3\xa9')
        with self.assertRaisesRegex(TemplateError, 'output limit'):
            render('abcé', {}, 4)


if __name__ == '__main__':
    unittest.main()
