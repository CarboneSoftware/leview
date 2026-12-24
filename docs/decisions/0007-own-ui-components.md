# 0007 — Own interface components

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

The design defines its own look, sizes and states for about fifteen components, an accent rule, keyboard
focus and screen-reader names (NFR-11, NFR-13). GPUI brings basic elements, not finished controls.

## Decision

Write the components in `crates/leview/src/ui`, from `design/html/foundations-components-*.html` and
`design/tokens.json`. Each is added in the first phase that needs it.

## Alternatives considered

- `gpui-component` 1.1.0 — about sixty components with their own visual language. Restyling them to this
  design is as much work as writing the few needed, and it ties Leview's GPUI version to another
  project.

## Consequences

- One text-editing core serves the fields and the text typed on an image.
- Accessibility is ours to get right: role, name, state and focus are part of a component being done.
- Do not add a component library for a single control.
