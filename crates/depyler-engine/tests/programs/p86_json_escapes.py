"""Where json says a broken escape stands."""
import json

for text in ['["\\u12"]', '["\\u12zz"]', '["ab\\u"]', '["\\u"', '"\\u123', '"\\u1234', '"\\ud83d\\u12"', '"\\ud83d\\uzzzz"', '"\\ud83d\\ude00"',
             '"\\u12 4"', '"\\u+123"', '"a\\q"', '"\\', '"a\\', '"abc', '{"a": "\\u00g0"}', '"\\u00e9\\u00"', '"x\ty"', '"\\u1234\\', '\n\n "\\u00"']:
    try:
        print(repr(json.loads(text)))
    except json.JSONDecodeError as e:
        print(repr(text), e)

# the first half of a pair, then something that is not its second half
print(len(json.loads('"\\ud83d\\u0041"')), json.loads('"\\ud83d\\u0041"')[1], json.loads('"\\ud83d\\ude00\\u0042"'))
