import * as THREE from 'three'
import { ATMOSPHERE_HEIGHT_EXAGGERATION, type AtmosphereParams } from './AtmosphereParams'
import { atmosphereFragment, fullscreenVertex, multipleScatteringFragment, transmittanceFragment } from './AtmosphereShaders'

const PHYSICAL_RADII: Record<string, number> = { Earth: 6_371_000, Mars: 3_389_500, Venus: 6_051_800, Titan: 2_574_700 }
export const DEBUG_ATMOSPHERE_LUT = false

export class AtmosphereRenderer {
  readonly mesh: THREE.Mesh<THREE.SphereGeometry, THREE.ShaderMaterial>
  private transmittance: THREE.WebGLRenderTarget
  private multiple: THREE.WebGLRenderTarget
  private readonly transPass: THREE.ShaderMaterial
  private readonly multiPass: THREE.ShaderMaterial
  private readonly quad: THREE.Mesh<THREE.PlaneGeometry, THREE.ShaderMaterial>
  private readonly passScene = new THREE.Scene()
  private readonly passCamera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0, 1)
  private ready = false
  private debugQuad: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial> | null = null

  constructor(readonly name: string, radius: number, params: AtmosphereParams) {
    this.transmittance = this.target(256, 64)
    this.multiple = this.target(32, 32)
    const physicalRadius = PHYSICAL_RADII[name] ?? 6_371_000
    const scale = radius / physicalRadius * ATMOSPHERE_HEIGHT_EXAGGERATION
    const top = 1 + (params.topRadius - 1) * ATMOSPHERE_HEIGHT_EXAGGERATION
    const densityScale = physicalRadius / (radius * ATMOSPHERE_HEIGHT_EXAGGERATION)
    const uniforms = {
      uBottom: { value: radius }, uTop: { value: radius * top },
      // Keep optical depth physical while exaggerating only the visible shell height.
      uBetaR: { value: new THREE.Vector3(...params.rayleigh).multiplyScalar(densityScale) },
      uBetaM: { value: new THREE.Vector3(...params.mieExtinction).multiplyScalar(densityScale) },
      uBetaS: { value: new THREE.Vector3(...params.mieScattering).multiplyScalar(densityScale) },
      uBetaA: { value: new THREE.Vector3(...params.absorption).multiplyScalar(densityScale) },
      uHR: { value: params.rayleighScaleHeight * scale }, uHM: { value: params.mieScaleHeight * scale },
      uLayerWidth: { value: params.absorptionLayer.width * scale }, uLayerHeight: { value: params.absorptionLayer.height * scale },
      uGround: { value: new THREE.Vector3(...params.groundAlbedo) }, uG: { value: params.mieG },
      uMieScale: { value: name === 'Earth' ? 0.12 : 1 },
      // Boost only near exact forward scattering, preserving the ordinary day-side appearance.
      uTransitBoost: { value: name === 'Earth' ? 2.4 : name === 'Venus' ? 0.18 : name === 'Mars' ? 0.12 : 0.2 },
      uCamPos: { value: new THREE.Vector3() }, uSunPos: { value: new THREE.Vector3() },
      uTrans: { value: this.transmittance.texture }, uMulti: { value: this.multiple.texture },
      // Artistically calibrates solar irradiance to the scene's restrained point-light exposure.
      uSunPower: { value: name === 'Earth' ? 1.4 : 5 }, uVenus: { value: name === 'Venus' ? 1 : 0 },
    }
    this.mesh = new THREE.Mesh(new THREE.SphereGeometry(radius * top, 48, 24), new THREE.ShaderMaterial({
      uniforms, vertexShader: `varying vec3 vPos; void main(){ vPos=position; gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.0); }`,
      // Front faces of the shell always lie in front of their own planet, so depth testing keeps the
      // shell visible while letting nearer bodies (e.g. the Moon) hide it.
      fragmentShader: atmosphereFragment, transparent: true, depthTest: true, depthWrite: false,
      blending: THREE.NormalBlending, premultipliedAlpha: false, side: THREE.FrontSide,
    }))
    this.mesh.renderOrder = 2
    this.mesh.frustumCulled = true
    const baseUniforms = { uBetaR: uniforms.uBetaR, uBetaM: uniforms.uBetaM, uBetaA: uniforms.uBetaA,
      uBottom: uniforms.uBottom, uTop: uniforms.uTop, uHR: uniforms.uHR, uHM: uniforms.uHM,
      uLayerWidth: uniforms.uLayerWidth, uLayerHeight: uniforms.uLayerHeight }
    this.transPass = new THREE.ShaderMaterial({ uniforms: baseUniforms, vertexShader: fullscreenVertex, fragmentShader: transmittanceFragment })
    this.multiPass = new THREE.ShaderMaterial({ uniforms: { uTrans: { value: this.transmittance.texture }, uBetaR: uniforms.uBetaR, uBetaM: uniforms.uBetaS, uG: uniforms.uG, uHR: uniforms.uHR, uHM: uniforms.uHM }, vertexShader: fullscreenVertex, fragmentShader: multipleScatteringFragment })
    this.quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), this.transPass)
    this.passScene.add(this.quad)
  }

  private target(width: number, height: number, type: THREE.TextureDataType = THREE.HalfFloatType): THREE.WebGLRenderTarget {
    const target = new THREE.WebGLRenderTarget(width, height, { format: THREE.RGBAFormat, type, minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter, wrapS: THREE.ClampToEdgeWrapping, wrapT: THREE.ClampToEdgeWrapping, depthBuffer: false, stencilBuffer: false })
    target.texture.generateMipmaps = false
    target.texture.colorSpace = THREE.NoColorSpace
    return target
  }

  renderLuts(renderer: THREE.WebGLRenderer): void {
    if (this.ready) return
    const oldTarget = renderer.getRenderTarget()
    const oldAutoClear = renderer.autoClear
    const oldXr = renderer.xr.enabled
    const oldViewport = renderer.getViewport(new THREE.Vector4())
    const oldScissor = renderer.getScissor(new THREE.Vector4())
    const oldScissorTest = renderer.getScissorTest()
    try {
      if (!renderer.extensions.has('EXT_color_buffer_float') && this.transmittance.texture.type === THREE.HalfFloatType) {
        this.transmittance.dispose(); this.multiple.dispose()
        this.transmittance = this.target(256, 64, THREE.UnsignedByteType)
        this.multiple = this.target(32, 32, THREE.UnsignedByteType)
        this.mesh.material.uniforms.uTrans.value = this.transmittance.texture
        this.mesh.material.uniforms.uMulti.value = this.multiple.texture
        this.multiPass.uniforms.uTrans.value = this.transmittance.texture
      }
      renderer.xr.enabled = false
      renderer.autoClear = true
      renderer.setScissorTest(false)
      this.quad.material = this.transPass
      renderer.setRenderTarget(this.transmittance)
      renderer.setViewport(0, 0, 256, 64)
      renderer.clear(true, false, false)
      renderer.render(this.passScene, this.passCamera)
      this.quad.material = this.multiPass
      renderer.setRenderTarget(this.multiple)
      renderer.setViewport(0, 0, 32, 32)
      renderer.clear(true, false, false)
      renderer.render(this.passScene, this.passCamera)
      this.ready = true
    } catch (error) {
      // Keep the shell's surface-opacity cap active if an unsupported target or shader fails.
      this.ready = true
      console.warn(`Atmosphere LUT generation failed for ${this.name}`, error)
    } finally {
      renderer.setRenderTarget(oldTarget)
      renderer.setViewport(oldViewport)
      renderer.setScissor(oldScissor)
      renderer.setScissorTest(oldScissorTest)
      renderer.autoClear = oldAutoClear
      renderer.xr.enabled = oldXr
    }
  }

  update(camera: THREE.Camera, sunWorld: THREE.Vector3): void {
    this.mesh.updateWorldMatrix(true, false)
    const uniforms = this.mesh.material.uniforms
    uniforms.uCamPos.value.copy(this.mesh.worldToLocal(camera.position.clone()))
    uniforms.uSunPos.value.copy(this.mesh.worldToLocal(sunWorld.clone()))
  }

  attachDebug(camera: THREE.Camera): void {
    if (!DEBUG_ATMOSPHERE_LUT || this.debugQuad) return
    const geometry = new THREE.PlaneGeometry(0.42, 0.24)
    const material = new THREE.MeshBasicMaterial({ map: this.transmittance.texture, depthTest: false, depthWrite: false, toneMapped: false })
    this.debugQuad = new THREE.Mesh(geometry, material)
    this.debugQuad.position.set(-0.65, 0.3, -1)
    this.debugQuad.renderOrder = 1000
    camera.add(this.debugQuad)
  }

  dispose(): void {
    this.mesh.geometry.dispose(); this.mesh.material.dispose(); this.transmittance.dispose(); this.multiple.dispose()
    this.transPass.dispose(); this.multiPass.dispose(); this.quad.geometry.dispose()
    this.debugQuad?.removeFromParent(); this.debugQuad?.geometry.dispose(); this.debugQuad?.material.dispose()
  }
}
