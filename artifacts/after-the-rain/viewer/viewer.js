import * as THREE from 'three';

const canvas = document.querySelector('canvas');
const status = document.querySelector('#status');
const yaw = document.querySelector('#yaw');
const pitch = document.querySelector('#pitch');
const reflections = document.querySelector('#reflections');
const stage = document.querySelector('#stage');
const config = JSON.parse(document.querySelector('#painting-data').textContent);
const { albedo, normal, orm, specular } = config.maps;
document.querySelector('h1').textContent = config.title;
document.title = config.title + ' · Pigment Studio';
yaw.value = config.tilt[0];
pitch.value = config.tilt[1];
reflections.checked = config.reflection_only;

async function start() {
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true });
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = .72;
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(34, 1, .01, 30);
  const room = makeRoom();
  scene.environment = room;
  const fill = new THREE.DirectionalLight(0xe6edff, 1.0);
  fill.position.set(...config.light_direction);
  scene.add(fill);

  const loader = new THREE.TextureLoader();
  const [color, relief, roughness, strength] = await Promise.all(
    [albedo, normal, orm, specular].map(path => loader.loadAsync(path))
  );
  color.colorSpace = THREE.SRGBColorSpace;
  const material = new THREE.MeshPhysicalMaterial({
    map: color, normalMap: relief, normalScale: new THREE.Vector2(.7, .7),
    roughness: 1, roughnessMap: roughness, metalness: 0, specularIntensityMap: strength,
    envMapIntensity: 1.35, specularIntensity: config.sheen
  });
  const reflectionMaterial = material.clone();
  reflectionMaterial.map = null;
  reflectionMaterial.color.set(0x000000);
  const unlitMaterial = new THREE.MeshBasicMaterial({ map: color });
  const ratio = config.width / config.height;
  const panelWidth = 2 * Math.min(1, ratio);
  const panelHeight = panelWidth / ratio;
  const panel = new THREE.Group();
  scene.add(panel);
  const front = new THREE.Mesh(new THREE.PlaneGeometry(panelWidth, panelHeight), material);
  const backing = new THREE.Mesh(new THREE.BoxGeometry(panelWidth + .026, panelHeight + .026, .062),
    new THREE.MeshStandardMaterial({color: 0x322b26, roughness: .88}));
  backing.position.z = -.032;
  panel.add(front, backing);

  function draw() {
    const w = stage.clientWidth;
    const h = stage.clientHeight;
    if (!w || !h) return;
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.position.z = Math.max(3.65, (panelWidth * 1.975) / camera.aspect);
    camera.updateProjectionMatrix();
    panel.rotation.set(THREE.MathUtils.degToRad(Number(pitch.value)),
      THREE.MathUtils.degToRad(Number(yaw.value)), 0, 'YXZ');
    front.material = reflections.checked ? reflectionMaterial : (config.lighting ? material : unlitMaterial);
    renderer.render(scene, camera);
    for (const input of [yaw, pitch]) {
      input.nextElementSibling.value = Number(input.value) + '°';
    }
  }

  function setAngles(x, y) {
    yaw.value = Math.round(THREE.MathUtils.clamp(x, -45, 45));
    pitch.value = Math.round(THREE.MathUtils.clamp(y, -45, 45));
    draw();
  }

  let drag;
  canvas.addEventListener('pointerdown', event => {
    if (!event.isPrimary || event.button !== 0) return;
    canvas.focus();
    canvas.setPointerCapture(event.pointerId);
    drag = { id: event.pointerId, x: event.clientX, y: event.clientY,
      yaw: Number(yaw.value), pitch: Number(pitch.value) };
  });
  canvas.addEventListener('pointermove', event => {
    if (drag?.id === event.pointerId) {
      setAngles(drag.yaw + (event.clientX - drag.x) * .28,
        drag.pitch + (event.clientY - drag.y) * .28);
    }
  });
  canvas.addEventListener('lostpointercapture', () => { drag = undefined; });
  canvas.addEventListener('keydown', event => {
    const delta = {ArrowLeft: [-5, 0], ArrowRight: [5, 0], ArrowUp: [0, -5], ArrowDown: [0, 5]}[event.key];
    if (!delta) return;
    event.preventDefault();
    setAngles(Number(yaw.value) + delta[0], Number(pitch.value) + delta[1]);
  });
  for (const control of [yaw, pitch, reflections]) control.addEventListener('input', draw);
  document.querySelector('#reset').addEventListener('click', () => setAngles(0, 0));
  new ResizeObserver(draw).observe(stage);
  draw();
  status.hidden = true;
  document.querySelector('fieldset').disabled = false;
}

// Linear radiance for a fixed studio room. PMREM filters it by the paint roughness.
function makeRoom() {
  const w = 256, h = 128;
  const data = new Uint16Array(w * h * 4);
  const half = THREE.DataUtils.toHalfFloat;
  for (let y = 0; y < h; y++) {
    const theta = Math.PI * (y + .5) / h;
    for (let x = 0; x < w; x++) {
      const phi = 2 * Math.PI * (x + .5) / w - Math.PI;
      const ray = [Math.cos(phi) * Math.sin(theta), -Math.cos(theta), Math.sin(phi) * Math.sin(theta)];
      const t = [3, 2.5, 3.5].map((extent, i) => extent / Math.max(.00001, Math.abs(ray[i])));
      const axis = t.indexOf(Math.min(...t));
      const [a, b, c] = ray.map(v => v * t[axis]);
      let rgb = [[.27,.29,.34],[.16,.14,.13],[.23,.25,.29]][axis];
      if (axis === 0 && Math.abs(b) < 1.8 && Math.abs(c) < 2.5 && Math.abs(b) > .07 && Math.abs(c) > .07)
        rgb = [7, 7.5, 8];
      if (axis === 1 && ray[1] > 0 && Math.abs(a) < 2.2 && Math.abs(c) < 2.5)
        rgb = [5.4, 5.1, 4.8];
      if (axis === 2 && ray[2] > 0 && Math.abs(a + .8) < 1.35 && Math.abs(b - .3) < 1.3 && Math.abs(a + .8) > .06)
        rgb = [4.8, 4.9, 5];
      data.set([...rgb.map(half), half(1)], (y * w + x) * 4);
    }
  }
  const map = new THREE.DataTexture(data, w, h, THREE.RGBAFormat, THREE.HalfFloatType);
  map.mapping = THREE.EquirectangularReflectionMapping;
  map.colorSpace = THREE.LinearSRGBColorSpace;
  map.minFilter = THREE.LinearFilter;
  map.magFilter = THREE.LinearFilter;
  map.needsUpdate = true;
  return map;
}

start().catch(error => {
  console.error(error);
  status.textContent = 'The painting could not load. This viewer needs a browser with WebGL 2 enabled.';
});
