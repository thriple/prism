# Prism → Beverly GLB: joints and wheels (addendum to 50a, brief 57)

Written by Prism's File > Export > **Game engine (Beverly, Godot, Unity)**, as GLB 2.0, metres, Y up. Everything here is under a node's `extras.prism`, beside `kind`, `definition` and `tags` (brief 50a). Beverly reads what it understands and ignores the rest.

## `extras.prism.joint`

A joint the node turns or slides on.

| Field | Type | Meaning |
|---|---|---|
| `kind` | `"hinge"` or `"slide"` | Turns about the axis, or moves along it. |
| `space` | `"local"` or `"world"` | `local`: anchor and axis are in this node's own axes (a wheel's built-in hinge). `world`: in the scene's (a joint made with Prism's Hinge or Slide tool). |
| `anchor` | `[x, y, z]` | A point on the axis (metres). |
| `axis` | `[x, y, z]` | The axis direction, unit length. |
| `other` | string, optional | The name of the node it joins. A world joint always has one. A local one has none: it joins whatever holds it (the chassis). |
| `min`, `max` | number, optional | The limits from the pose it was made at: radians for a hinge, metres for a slide. Missing means no limit that way. |
| `stopped` | `true`, optional | Held where it is for now. |

The layout follows the Khronos physics draft (`KHR_physics_rigid_bodies`): an anchor, an axis, and limits. If that draft is finished, Prism can write it as well. For Bevy, a hinge maps to Avian's or Rapier's revolute joint, and a slide to a prismatic joint.

## `extras.prism.wheel`

On a wheel's node, beside its `joint` (a local hinge about its own X).

| Field | Type | Meaning |
|---|---|---|
| `radius` | number | To the top of the tread band (metres). |
| `width` | number | The tire's section width (metres). |

The tire, hub and tread pitches are the node's children, as for any component.

## Still to come (brief 57 part 6)

- `normalTexture` on the tire's material, with a TANGENT attribute on its mesh, for the game version (low-poly plus a normal map).
