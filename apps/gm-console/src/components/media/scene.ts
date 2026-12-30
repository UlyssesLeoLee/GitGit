import * as THREE from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import { extensionOf } from '@/lib/media';

export interface ModelStats {
  triangles: number;
  vertices: number;
  meshes: number;
  materials: number;
  size: [number, number, number];
  animations: number;
}

interface Loaded {
  object: THREE.Object3D;
  clips: THREE.AnimationClip[];
}

function meshOf(geometry: THREE.BufferGeometry): Loaded {
  if (!geometry.getAttribute('normal')) geometry.computeVertexNormals();
  const material = new THREE.MeshStandardMaterial({
    color: geometry.getAttribute('color') ? 0xffffff : 0xb9c4e6,
    vertexColors: geometry.hasAttribute('color'),
    roughness: 0.75,
    side: THREE.DoubleSide,
  });
  return { object: new THREE.Mesh(geometry, material), clips: [] };
}

/** The loaders are large, so each is fetched only for its own format. */
async function load(url: string, path: string): Promise<Loaded> {
  const folder = url.slice(0, url.lastIndexOf('/') + 1);
  switch (extensionOf(path)) {
    case 'glb':
    case 'gltf': {
      const { GLTFLoader } = await import('three/examples/jsm/loaders/GLTFLoader.js');
      const { MeshoptDecoder } = await import('three/examples/jsm/libs/meshopt_decoder.module.js');
      const gltf = await new GLTFLoader().setMeshoptDecoder(MeshoptDecoder).loadAsync(url);
      return { object: gltf.scene, clips: gltf.animations };
    }
    case 'obj': {
      const { OBJLoader } = await import('three/examples/jsm/loaders/OBJLoader.js');
      const text = (await new THREE.FileLoader().loadAsync(url)) as string;
      const loader = new OBJLoader();
      const library = /^mtllib\s+(.+?)\s*$/m.exec(text)?.[1];
      if (library) {
        const { MTLLoader } = await import('three/examples/jsm/loaders/MTLLoader.js');
        try {
          const file = library.split('/').map(encodeURIComponent).join('/');
          const materials = await new MTLLoader().setPath(folder).loadAsync(file);
          loader.setMaterials(materials);
        } catch {
          // The shape is still worth seeing without its materials.
        }
      }
      return { object: loader.parse(text), clips: [] };
    }
    case 'fbx': {
      const { FBXLoader } = await import('three/examples/jsm/loaders/FBXLoader.js');
      const object = await new FBXLoader().loadAsync(url);
      return { object, clips: object.animations };
    }
    case 'stl': {
      const { STLLoader } = await import('three/examples/jsm/loaders/STLLoader.js');
      return meshOf(await new STLLoader().loadAsync(url));
    }
    case 'ply': {
      const { PLYLoader } = await import('three/examples/jsm/loaders/PLYLoader.js');
      return meshOf(await new PLYLoader().loadAsync(url));
    }
    case '3mf': {
      const { ThreeMFLoader } = await import('three/examples/jsm/loaders/3MFLoader.js');
      return { object: await new ThreeMFLoader().loadAsync(url), clips: [] };
    }
    case 'dae': {
      const { ColladaLoader } = await import('three/examples/jsm/loaders/ColladaLoader.js');
      const dae = await new ColladaLoader().loadAsync(url);
      if (!dae) throw new Error('empty file');
      return { object: dae.scene, clips: dae.scene.animations };
    }
    default:
      throw new Error(`no viewer for ${path}`);
  }
}

function each(object: THREE.Object3D, f: (mesh: THREE.Mesh, materials: THREE.Material[]) => void) {
  object.traverse((node) => {
    const mesh = node as THREE.Mesh;
    if (!mesh.isMesh) return;
    f(mesh, Array.isArray(mesh.material) ? mesh.material : [mesh.material]);
  });
}

function measure({ object, clips }: Loaded): { stats: ModelStats; box: THREE.Box3 } {
  const materials = new Set<THREE.Material>();
  const stats = { triangles: 0, vertices: 0, meshes: 0 };
  each(object, (mesh, used) => {
    const points = mesh.geometry.getAttribute('position')?.count ?? 0;
    stats.meshes += 1;
    stats.vertices += points;
    stats.triangles += Math.floor((mesh.geometry.getIndex()?.count ?? points) / 3);
    used.forEach((m) => materials.add(m));
  });
  const box = new THREE.Box3().setFromObject(object);
  const size = box.isEmpty() ? new THREE.Vector3() : box.getSize(new THREE.Vector3());
  return {
    box,
    stats: {
      ...stats,
      materials: materials.size,
      size: [size.x, size.y, size.z],
      animations: clips.length,
    },
  };
}

/**
 * One camera for several viewers, so two versions are always seen from the
 * same side and at the same scale: a model that grew looks larger.
 */
export class SharedCamera {
  private readonly members = new Set<ModelScene>();
  private readonly box = new THREE.Box3();
  private touched = false;

  add(scene: ModelScene) {
    this.members.add(scene);
  }
  remove(scene: ModelScene) {
    this.members.delete(scene);
  }
  include(box: THREE.Box3) {
    this.box.union(box);
    if (!this.touched) this.reset();
  }
  reset() {
    this.touched = false;
    this.members.forEach((m) => m.frame(this.box));
  }
  moved(from: ModelScene) {
    this.touched = true;
    this.members.forEach((m) => m !== from && m.follow(from));
  }
}

/** A canvas showing one model. Draws only when something changed. */
export class ModelScene {
  private readonly renderer: THREE.WebGLRenderer;
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.PerspectiveCamera(40, 1, 0.01, 1000);
  private readonly controls: OrbitControls;
  private readonly clock = new THREE.Clock();
  private readonly resize: ResizeObserver;
  private loaded: Loaded | null = null;
  private mixer: THREE.AnimationMixer | null = null;
  private frameId = 0;
  private closed = false;
  private following = false;

  constructor(
    private readonly host: HTMLElement,
    private readonly shared: SharedCamera,
  ) {
    this.renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    host.appendChild(this.renderer.domElement);
    this.scene.add(new THREE.HemisphereLight(0xffffff, 0x8088a8, 1.7));
    const sun = new THREE.DirectionalLight(0xffffff, 1.9);
    sun.position.set(3, 5, 4);
    this.camera.add(sun);
    this.scene.add(this.camera);
    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.addEventListener('change', () => {
      if (!this.following) this.shared.moved(this);
      this.draw();
    });
    this.resize = new ResizeObserver(() => this.fit());
    this.resize.observe(host);
    shared.add(this);
    this.fit();
  }

  async show(url: string, path: string): Promise<ModelStats> {
    const loaded = await load(url, path);
    if (this.closed) {
      discard(loaded.object);
      throw new Error('closed');
    }
    this.loaded = loaded;
    this.scene.add(loaded.object);
    const { stats, box } = measure(loaded);
    if (stats.meshes === 0) throw new Error('no meshes');
    this.shared.include(box);
    this.draw();
    return stats;
  }

  wireframe(on: boolean) {
    if (!this.loaded) return;
    each(this.loaded.object, (_, materials) =>
      materials.forEach((m) => {
        if ('wireframe' in m) m.wireframe = on;
      }),
    );
    this.draw();
  }

  animate(on: boolean) {
    const clip = this.loaded?.clips[0];
    this.mixer?.stopAllAction();
    this.mixer = null;
    if (on && clip && this.loaded) {
      this.mixer = new THREE.AnimationMixer(this.loaded.object);
      this.mixer.clipAction(clip).play();
      this.clock.start();
    }
    this.draw();
  }

  /** Look at all of `box` from the front, a little to the side and above. */
  frame(box: THREE.Box3) {
    const ball = box.getBoundingSphere(new THREE.Sphere());
    const radius = ball.radius || 1;
    this.camera.near = radius / 100;
    this.camera.far = radius * 100;
    this.camera.updateProjectionMatrix();
    const away = new THREE.Vector3(0.6, 0.45, 1).normalize().multiplyScalar(radius * 3.2);
    this.move(ball.center.clone().add(away), ball.center);
  }

  follow(other: ModelScene) {
    this.move(other.camera.position, other.controls.target);
  }

  private move(position: THREE.Vector3, target: THREE.Vector3) {
    this.following = true;
    this.camera.position.copy(position);
    this.controls.target.copy(target);
    this.controls.update();
    this.following = false;
    this.draw();
  }

  private fit() {
    const { clientWidth: width, clientHeight: height } = this.host;
    if (!width || !height) return;
    this.renderer.setSize(width, height);
    this.camera.aspect = width / height;
    this.camera.updateProjectionMatrix();
    this.draw();
  }

  private draw() {
    if (this.frameId || this.closed) return;
    this.frameId = requestAnimationFrame(() => {
      this.frameId = 0;
      this.mixer?.update(this.clock.getDelta());
      this.renderer.render(this.scene, this.camera);
      if (this.mixer) this.draw();
    });
  }

  close() {
    this.closed = true;
    cancelAnimationFrame(this.frameId);
    this.shared.remove(this);
    this.resize.disconnect();
    this.controls.dispose();
    if (this.loaded) discard(this.loaded.object);
    this.renderer.dispose();
    // A browser allows only a few contexts, and frees them late by itself.
    this.renderer.forceContextLoss();
    this.renderer.domElement.remove();
  }
}

function discard(object: THREE.Object3D) {
  each(object, (mesh, materials) => {
    mesh.geometry.dispose();
    materials.forEach((m) => {
      Object.values(m).forEach((v) => v instanceof THREE.Texture && v.dispose());
      m.dispose();
    });
  });
}
