# Visualization

This area specifies presentation of the model: the real-time viewport, sun and shadows, cameras,
walkthroughs, appearance, lighting, and photoreal output through RenderBuilder over the Arc Scene
contract. Until RenderBuilder is ready, ArchBuilder makes simple photorealistic
pictures with a small path tracer of its own, kept in one module so that it can be taken out.

## Domain objects

| Object | Key properties | Relationships |
|---|---|---|
| Sun setting | Location, date, time or range, interval | Read by views, studies and render scenes |
| Camera | Eye, target, field of view, crop | Belongs to a 3D view |
| Walkthrough | Keyframes, path, duration, frame rate | Produces frames |
| Presentation state | Camera, sun, visual style, visibility, section | Named, recallable |
| Light source | Photometric data, color, intensity, group | Defined in light fixture families |
| Render job | Arc Scene snapshot, settings, outputs | Sent to RenderBuilder |

## Real-time display

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-VIS-001 | Real-time viewport | Displays models with shading, edges, shadows, ambient occlusion and transparency at interactive frame rates for large models, using GPU-driven rendering. | T1 | 2 |
| AB-VIS-002 | Sun and shadows | Positions the sun from the document's location, date and time, casts shadows in views and shows a 3D sun path diagram. | T2 | 2 |
| AB-VIS-003 | Cameras | Places perspective cameras with eye height, target, field of view and crop, and edits them by grips. | T1 | 2 |
| AB-VIS-004 | Presentation states | Saves named states of camera, sun, environment and sky, visual style, visibility and section, and transitions between them. | T2 | 2 |
| AB-VIS-005 | Appearance editing | Edits material appearance on the Arc Scene material model and maps textures per face with scale, rotation and offset, repeated or clamped. Editable values are base color, metalness, roughness, index of refraction, coat and opacity, and textures can drive color, roughness, metalness, normal, occlusion and displacement, each with its color space. | T2 | 2 |
| AB-VIS-006 | Sketch-style display | Draws edges in a hand-drawn style with line jitter and extension. | T3 | 3 |
| AB-VIS-013 | Graphics performance settings | Sets per user the shadow, ambient occlusion and edge quality, the level of detail while navigating, the frame rate limit, the graphics memory limit and the number of worker threads. Settings are stored outside documents and never change geometry, quantities or exports. | T2 | 3 |

## Studies and rendering

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-VIS-007 | Solar studies | Animates shadows over a day or over several days at an interval and exports frames. | T2 | 4 |
| AB-VIS-008 | Walkthroughs | Records keyframed camera paths and exports frames from the viewport or through RenderBuilder. | T2 | 4 |
| AB-VIS-009 | Photoreal rendering | Exports the current view as an Arc Scene to RenderBuilder and streams model changes to it; stills, panoramas and illuminance images come back over local communication. | T2 | 4 |
| AB-VIS-010 | Lighting | Uses light fixture families with photometric data files and light groups that can be dimmed together in renders. | T2 | 4 |
| AB-VIS-011 | Render representations | Gives entourage and planting families a render representation separate from their drawing representation. | T2 | 4 |
| AB-VIS-012 | Live visualization link | Streams the model to MeshBuilder for scene work, keeping element identity so updates replace previous geometry. | T3 | 4 |
| AB-VIS-014 | Environment lighting | Lights the 3D viewport and render scenes from a high-dynamic-range environment image (Radiance HDR or OpenEXR) or a shipped preset, with rotation, intensity and exposure saved per environment. Without an environment, sun and sky light the scene. | T2 | 4 |
| AB-VIS-015 | Sky and background | Sets the background of a 3D view to a sky that follows the sun position with a haze value, a color gradient or an image, saved with the view and passed to render scenes. | T2 | 4 |
| AB-VIS-016 | Render queue | Renders one or several saved views through RenderBuilder with resolution, image format, quality preset and output naming per job. Jobs run from a recorded revision without blocking editing, show progress and a preview, and can be stopped keeping the current image or canceled. | T2 | 4 |
| AB-VIS-017 | Graphics adapter and fallback | Lists the graphics adapters, lets the user choose one, and falls back to software rendering with a notice when hardware initialization fails. | T2 | 3 |
