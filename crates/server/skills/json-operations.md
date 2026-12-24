# JSON operations for apply_batch

Prefer OCD `source` (`skill://fagent/ocd.md`): it compiles to these same operations.
`operations` stay supported, alone or after a `source` in one batch.

These are ordered `tools/call` parameter objects for a fresh project whose
`create_project` response supplied revision 0. Replace `PROJECT_ID` with its ID;
sample IDs, colors and text are illustrative, not design requirements. The first batch
creates a reusable master, a shared text style, two instances and a named scheme; the
second instance sets the master root's `fill` on itself and overrides the descendant
`label`. The second batch edits text with `update_node`, `id` and
`props.text`/`fontSize`; there is no `update_text`, `nodeId` or `props.content`. The
third changes a token.

<!-- structured-authoring-calls -->
```json
[
  {"name":"apply_batch","arguments":{"projectId":"PROJECT_ID","expectedRevision":0,"idempotencyKey":"author-setup","operations":[
    {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
    {"op":"upsert_token","token":{"id":"ink","name":"Ink","type":"color","value":{"default":"#112233","themes":{"a2":"#553311"}}}},
    {"op":"upsert_style","style":{"id":"body","name":"Body","kind":"text","value":{"fontId":"font_bundled","fontSize":16,"lineHeight":24}}},
    {"op":"create_node","id":"card","kind":"frame","parentId":"page","props":{"component":{"name":"Card"},"width":240,"height":80,"layout":{"mode":"column","padding":12}}},
    {"op":"create_node","id":"label","kind":"text","parentId":"card","props":{"text":"Hello","styleId":"body","width":"fill","height":"hug","fill":{"tokenId":"ink"}}},
    {"op":"create_node","id":"screen","kind":"frame","parentId":"page","props":{"width":640,"height":480,"layout":{"mode":"column","gap":16}}},
    {"op":"create_node","id":"first","kind":"instance","parentId":"screen","props":{"componentId":"card"}},
    {"op":"create_node","id":"second","kind":"instance","parentId":"screen","props":{"componentId":"card","theme":"a2","fill":"#F8FAFC","overrides":{"label":{"text":"Welcome"}}}}
  ]}},
  {"name":"apply_batch","arguments":{"projectId":"PROJECT_ID","expectedRevision":1,"idempotencyKey":"author-edit","operations":[
    {"op":"update_node","id":"label","props":{"text":"Hello again","fontSize":18}}
  ]}},
  {"name":"apply_batch","arguments":{"projectId":"PROJECT_ID","expectedRevision":2,"idempotencyKey":"author-token","operations":[
    {"op":"upsert_token","token":{"id":"ink","name":"Ink","type":"color","value":{"default":"#223344","themes":{"a2":"#664422"}}}}
  ]}}
]
```

In the inbox, a file with any name but `.ocd` holds a **pure JSON array** of
operations, e.g. `<inboxDir>/ops.json`:

<!-- structured-authoring-file-operations -->
```json
[{"op":"update_node","id":"label","props":{"text":"Saved JSON","fontSize":18}}]
```

Apply it with this call (it never evaluates JS or other code):

<!-- structured-authoring-file-call -->
```json
{"name":"apply_batch_file","arguments":{"projectId":"PROJECT_ID","expectedRevision":3,"idempotencyKey":"author-file","path":"ops.json"}}
```
