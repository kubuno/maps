export interface AtmosphereParams {
  bottomRadius: number
  topRadius: number
  rayleigh: [number, number, number]
  rayleighScaleHeight: number
  mieScattering: [number, number, number]
  mieExtinction: [number, number, number]
  mieScaleHeight: number
  mieG: number
  absorption: [number, number, number]
  absorptionLayer: { width: number; height: number }
  groundAlbedo: [number, number, number]
}

// Radii are normalized to the planet; AtmosphereRenderer applies one shared
// height exaggeration to preserve each body's atmospheric thickness ratio.
export const ATMOSPHERE_HEIGHT_EXAGGERATION = 4

export const atmospherePreset = (body: 'Earth' | 'Mars' | 'Venus' | 'Titan'): AtmosphereParams => {
  const common = { bottomRadius: 1, absorptionLayer: { width: 25_000, height: 15_000 } }
  switch (body) {
    // Scattering and absorption coefficients are inverse metres, matching the scale heights below.
    case 'Earth': return { ...common, topRadius: 1.025, rayleigh: [5.802e-6, 1.355e-5, 3.31e-5], rayleighScaleHeight: 8_000, mieScattering: [3.996e-6, 3.996e-6, 3.996e-6], mieExtinction: [4.44e-6, 4.44e-6, 4.44e-6], mieScaleHeight: 1_200, mieG: 0.8, absorption: [6.5e-7, 1.88e-6, 8.5e-8], groundAlbedo: [0.3, 0.3, 0.3] }
    case 'Mars': return { ...common, topRadius: 1.018, rayleigh: [2.2e-7, 1.6e-7, 1.0e-7], rayleighScaleHeight: 11_000, mieScattering: [1.8e-6, 1.05e-6, 5.5e-7], mieExtinction: [2.1e-6, 1.25e-6, 7.0e-7], mieScaleHeight: 10_000, mieG: 0.72, absorption: [5.5e-7, 2.8e-7, 1.2e-7], absorptionLayer: { width: 18_000, height: 8_000 }, groundAlbedo: [0.24, 0.16, 0.11] }
    case 'Venus': return { ...common, topRadius: 1.09, rayleigh: [1.8e-5, 2.1e-5, 2.5e-5], rayleighScaleHeight: 15_900, mieScattering: [2.8e-4, 2.4e-4, 1.8e-4], mieExtinction: [3.0e-4, 2.6e-4, 2.0e-4], mieScaleHeight: 15_000, mieG: 0.78, absorption: [1.2e-5, 1.0e-5, 5.8e-6], absorptionLayer: { width: 28_000, height: 19_000 }, groundAlbedo: [0.82, 0.78, 0.62] }
    case 'Titan': return { ...common, topRadius: 1.06, rayleigh: [6.5e-6, 8.2e-6, 1.25e-5], rayleighScaleHeight: 20_000, mieScattering: [3.8e-5, 2.0e-5, 7.2e-6], mieExtinction: [4.2e-5, 2.3e-5, 9.0e-6], mieScaleHeight: 15_000, mieG: 0.76, absorption: [1.5e-6, 4.8e-6, 1.1e-5], absorptionLayer: { width: 30_000, height: 20_000 }, groundAlbedo: [0.3, 0.19, 0.09] }
  }
}
