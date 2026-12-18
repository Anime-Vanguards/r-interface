// How a picture's text was drawn: every glyph on a whole pixel, or at quarters of one. An ordinary Roblox Studio has done both,
// in the same version (quarter pixels on 2026-12-16, whole ones on 2026-12-17), so a picture with text says which it has
// (`recorded.text_drawing`), and run.mjs scores it only against an r-interface that draws the same way.
//
// The test is one label of the same letter, six times: on whole pixels all six have one shape, at quarter pixels they have
// several, since a letter's width is not a whole number of quarters at this size and scale.
export const CONTROL = { text: 'iiiiii', viewport: [240, 40], scale: 1.5 };

// The label, as a fixture r-interface runs and as the body the recording side builds in Studio
export const CONTROL_BODY = `local back = Instance.new("Frame")
back.Name = "TextDrawing"
back.Size = UDim2.fromOffset(${CONTROL.viewport[0]}, ${CONTROL.viewport[1]})
back.BackgroundColor3 = Color3.new(0, 0, 0)
back.BorderSizePixel = 0
local label = Instance.new("TextLabel")
label.BackgroundTransparency = 1
label.BorderSizePixel = 0
label.Position = UDim2.fromOffset(10, 6)
label.Size = UDim2.fromOffset(200, 28)
label.Font = Enum.Font.SourceSans
label.TextSize = 18
label.TextColor3 = Color3.new(1, 1, 1)
label.TextXAlignment = Enum.TextXAlignment.Left
label.Text = "${CONTROL.text}"
label.Parent = back
`;
export const CONTROL_FIXTURE = `return function(Target)\n${CONTROL_BODY}back.Parent = Target\nend\n`;

// The letters in a box of a picture ({ width, height, data: RGBA }), split at its blank columns: each letter's columns as text
export function letterShapes(image, [x0, y0, w, h]) {
	const at = (x, y) => image.data[(y * image.width + x) * 4 + 1];
	const blank = at(x0, y0);
	const letters = [];
	let letter = null;
	for (let x = x0; x < Math.min(x0 + w, image.width); x++) {
		const column = [];
		for (let y = y0; y < Math.min(y0 + h, image.height); y++) column.push(at(x, y));
		if (column.every((v) => Math.abs(v - blank) <= 3)) letter = null;
		else {
			if (!letter) letters.push(letter = []);
			letter.push(column.join(','));
		}
	}
	return letters.map((columns) => columns.join('|'));
}

// 'whole', 'quarter', or null when the six letters can't be told apart in the box
export function textDrawing(image, box = [0, 0, CONTROL.viewport[0] * CONTROL.scale, CONTROL.viewport[1] * CONTROL.scale]) {
	const letters = letterShapes(image, box).slice(0, CONTROL.text.length);
	if (letters.length !== CONTROL.text.length) return null;
	return new Set(letters).size === 1 ? 'whole' : 'quarter';
}
