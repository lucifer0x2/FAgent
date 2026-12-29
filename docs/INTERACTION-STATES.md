# Flat interaction states (P27a+b)

Every non-page drawing node may author `props.states`, an object keyed by `hover`,
`pressed`, `focus` and `disabled`. Each value is a flat visual override object.
Only `fill`, `opacity`, `radius`, `effects` and `blendMode`, plus `stroke`, `shadow` and `cornerSmoothing` on box
kinds (frame/group/rectangle/image), are accepted. A `vector` takes `fill`, `opacity`, `effects`, `blendMode`,
`stroke` and `shadow` ([below](#vectors)). Text color uses `fill`. Base property
types, ranges and typed references apply. The real stroke schema is
`{color,width?,align?,dash?,dashOffset?,cap?}`, including four-side arrays; `strokeColor` and
`strokeWidth` are aliases rejected by the base catalog. A state `shadow` uses the
base shadow schema: an array of 0..8 layers `{x?,y?,blur?,spread?,color,inset?,blendMode?,showBehind?}`. A list of fills replaces the
whole resting `fill`.
Font weight has no base property and is unsupported in states.

Instances inherit the component master's declarations through expansion; their
virtual children retain each master child's own states. An instance may author its
own root `states` and descendant `overrides.<childId>.states`; each merges per state
over the master's declarations (for example
`{"componentId":"button","states":{"hover":{"fill":"#1d4ed8"}}}`). Reference
component definitions expose `resolvedStates` under the same opt-in mode/filter
as scoped nodes. See [Components and instances](COMPONENTS.md).

```json
{"op":"update_node","id":"button","props":{"states":{
  "hover":{"fill":{"tokenId":"brand"}},
  "pressed":{"opacity":0.8},
  "focus":{"stroke":{"color":"#93C5FD","width":2},
           "shadow":[{"spread":3,"color":"#93C5FD66"}]},
  "disabled":{"opacity":0.4}
}}}
```

`update_node` replaces the whole `states` object; `{}` clears it. A missing state
or empty override leaves resting visuals. No nesting, inheritance, selectors or
state combinations: activating a parent never changes a child's props. A state
stroke replaces the entire stroke object, using width 1 and align inside when
omitted. There is no deep merge with the resting stroke. A state stroke list
(Task 55) likewise replaces every resting entry; a state object over a resting list
leaves one stroke, and `[]` clears all strokes in that state. A state shadow likewise
replaces the whole resting layer list (layers are not appended); `[]` clears the
resting shadow in that state, and `null` is rejected as on the base prop.

Unknown names/keys fail `VALIDATION_FAILED`, with full paths such as
`props.states.hover.width` and `props.states.foo`, `allowedKeys`, node identity and
operation index. Invalid refs and ranges fail at the state property path.
Validation covers every theme and dependent token/style update. Failure leaves
revision, authored data and idempotency state unchanged.

### Vectors

On a `vector` (Task 61) a state's `stroke` patches the resting one key by key: with
`{"color":"#2563EB"}` an icon keeps its width, cap, join and dash, whether
the resting color is a solid or a paint, and `{"dash":[]}` makes it solid. The width 1 of a replaced
stroke would thin every hovered icon. A `shadow` replaces all layers, as on a box. The merge happens
once, when properties are resolved, so `resolvedProps.states`, `resolvedStates`, the preview and
`render_frame` show the whole stroke; authored `props` keep what was written. On an instance of an
[icon](COMPONENTS.md#icons) it follows the merge of the instance's props, so a state keeps the width
that the instance shows at rest. A state's stroke needs
a color, its own or the resting one. A `fill` replaces the node's; entries of `path` with a paint
of their own keep it.

## Reading implementation context

`get_subtree` and context `props.states` always retain the authored references
(unless the caller's `properties` filter excludes states). Context's normal
`resolvedProps.states` contains theme-resolved values, alongside resting props.
Optional `statesMode:"resolved"` adds per-node `resolvedStates`, containing each
declared state with only keys differing from the resting resolved properties.
Nodes without states omit that field. `compact:true` keeps this same differing
rule and retains resources referenced only inside states. A properties filter
that excludes states also excludes `resolvedStates`.

Omitted mode and `statesMode:"none"` preserve the old response shape, including
cursor scope. Resolved mode binds pagination: reusing its cursor with another
mode fails `INVALID_CURSOR`. Map declared hover/pressed/focus/disabled to CSS
`:hover`, `:active`, `:focus-visible` and `[disabled]`; never invent variants.

## Rendering and geometry

`render_frame state` and the HTTP scene query accept
`default|hover|pressed|focus|disabled`, defaulting to default. A named state applies
to every node declaring it in that frame. This is a whole-frame variant preview,
not a simulation of one pointer or browser focus. Different states produce
different scene keys; an identical request reuses its job.

Layout and text measurement always use resting props. After compute, the server
overlays resolved visual values onto scene nodes before PNG rendering. Bounds,
child positions and text lines therefore stay identical, including when an
inside stroke changes width. Only the resting border reserves layout space;
state borders paint over that geometry. Outside/center strokes may paint outside
the node bounds according to their normal stroke semantics. A state shadow also
paints after layout: it never changes bounds, and outer layers may paint outside
them like resting shadows.

If no node in the frame declares a requested non-default state, the image equals
default and scene/job diagnostics contain the string `STATE_NOT_DECLARED`.
A state shadow that cannot be applied keeps the resting shadow and adds
`STATE_SHADOW_INVALID`; validation applies the same rules, so this is a safety net.
The concrete state remains in provenance and cache identity. Viewer rendering
uses the same computed scene; no viewer state picker or pointer activation is
added in this slice. No schema/DB migration is needed.

## P07a animation compatibility

P07a has no `to` property: animations require explicit `keyframes`; hover requires
exactly one keyframe. This existing contract stays intact. P27 does not invent an
implicit `states.hover` animation target or allow missing keyframes. When
authoring both, supply compatible explicit hover keyframes. Static state renders
show the selected variant and do not run animations.
