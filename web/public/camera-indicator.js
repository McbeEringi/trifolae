export function createCameraIndicator(container, selectView) {
  const rig = document.createElement("div");
  rig.className = "camera-axis-rig";
  container.append(rig);

  for (const name of ["+X", "-X", "+Y", "-Y", "+Z", "-Z"]) {
    const spoke = document.createElement("div");
    spoke.className = "camera-axis";
    spoke.dataset.view = name;
    const line = document.createElement("span");
    line.className = "camera-axis-line";
    line.setAttribute("aria-hidden", "true");
    const anchor = document.createElement("div");
    anchor.className = "camera-axis-tip-anchor";
    const button = document.createElement("button");
    button.type = "button";
    button.className = "camera-axis-tip";
    button.textContent = name;
    button.setAttribute("aria-label", `${name} 方向から見る`);
    button.onclick = () => selectView(name);
    anchor.append(button);
    spoke.append(line, anchor);
    rig.append(spoke);
  }

  return ([rx, ry, rz, ux, uy, uz]) => {
    const dx = ry * uz - rz * uy;
    const dy = rz * ux - rx * uz;
    const dz = rx * uy - ry * ux;

    // The CSS rig uses +Y down. The inverse keeps button labels upright.
    rig.style.setProperty("--camera-rotation", `matrix3d(
      ${rx}, ${-ux}, ${dx}, 0, ${-ry}, ${uy}, ${-dy}, 0,
      ${rz}, ${-uz}, ${dz}, 0, 0, 0, 0, 1)`);
    rig.style.setProperty("--camera-inverse", `matrix3d(
      ${rx}, ${-ry}, ${rz}, 0, ${-ux}, ${uy}, ${-uz}, 0,
      ${dx}, ${-dy}, ${dz}, 0, 0, 0, 0, 1)`);

    container.hidden = false;
  };
}
