// The Color Blind Simulator tool's text. `vi` and `zh` have the shape of `en`; ../strings.ts gathers them into `S.tool`.
import type { Deficiency } from './logic';

/** A condition's names: the full deficiency (-opia, severity 100%) and a milder one (-anomaly). */
type Names = Record<Deficiency, { full: string; partial: string }>;

export const en = {
  name: 'Color Blind Simulator',
  description: 'Shows an image as people with a colour vision deficiency see it.',
  deficiency: 'Deficiency',
  deficiencies: {
    protan: 'Red (protan)',
    deutan: 'Green (deutan)',
    tritan: 'Blue (tritan)',
    achroma: 'No colour (achromat)',
  } satisfies Record<Deficiency, string>,
  severity: 'Severity',
  severityOption: (pct: number) => `${pct}%`,
  names: {
    protan: { full: 'Protanopia', partial: 'Protanomaly' },
    deutan: { full: 'Deuteranopia', partial: 'Deuteranomaly' },
    tritan: { full: 'Tritanopia', partial: 'Tritanomaly' },
    achroma: { full: 'Achromatopsia', partial: 'Achromatomaly' },
  } satisfies Names,
  /** "Deuteranopia", or "Deuteranomaly (60%)" for a milder severity (`pct` null at 100%). */
  condition: (name: string, pct: number | null) => (pct === null ? name : `${name} (${pct}%)`),
  affects: {
    protan: 'Red–green: the cones that sense red are missing or weak, so reds look darker and are mistaken for greens, browns and oranges.',
    deutan: 'Red–green, the most common kind: the cones that sense green are missing or weak, so reds, greens, browns and oranges are hard to tell apart.',
    tritan: 'Blue–yellow, and rare: the cones that sense blue are missing or weak, so blue is mistaken for green, and yellow for pink or violet.',
    achroma: 'No colour, and very rare: only light and dark are seen.',
  } satisfies Record<Deficiency, string>,
  severityHint: '100% is the full deficiency; less is a milder form, which is what most people with one have.',
  openImage: 'Open an image…',
  noImage: 'Open an image to see it as people with a colour vision deficiency do: a chart, a screenshot of a design, a photo.',
  original: 'Original',
  /** The simulated image's name for screen readers. */
  simulatedImage: (condition: string) => `The image as seen with ${condition}`,
  working: 'Simulating…',
  shrunk: (width: number, height: number, originalWidth: number, originalHeight: number) =>
    `Simulated at ${width} × ${height} px; the original is ${originalWidth} × ${originalHeight}.`,
  save: 'Save simulated image…',
  failed: 'The simulation failed: the app most likely ran out of memory. Try a smaller image.',
  tryAgain: 'Try again',
  method: 'Simulated with the model of Machado, Oliveira and Fernandes (2009), in linear RGB.',
};

export const vi: typeof en = {
  name: 'Mô phỏng mù màu',
  description: 'Cho thấy một bức ảnh trông thế nào với người có tật về sắc giác.',
  deficiency: 'Loại',
  deficiencies: {
    protan: 'Đỏ (protan)',
    deutan: 'Lục (deutan)',
    tritan: 'Lam (tritan)',
    achroma: 'Không màu (achromat)',
  },
  severity: 'Mức độ',
  severityOption: (pct) => `${pct}%`,
  names: {
    protan: { full: 'Mù màu đỏ (Protanopia)', partial: 'Yếu màu đỏ (Protanomaly)' },
    deutan: { full: 'Mù màu lục (Deuteranopia)', partial: 'Yếu màu lục (Deuteranomaly)' },
    tritan: { full: 'Mù màu lam (Tritanopia)', partial: 'Yếu màu lam (Tritanomaly)' },
    achroma: { full: 'Mù màu toàn phần (Achromatopsia)', partial: 'Yếu màu toàn phần (Achromatomaly)' },
  },
  condition: (name, pct) => (pct === null ? name : `${name}, ${pct}%`),
  affects: {
    protan: 'Đỏ – lục: tế bào nón cảm nhận màu đỏ bị thiếu hoặc yếu, nên màu đỏ trông tối hơn và dễ bị nhầm với xanh lục, nâu và cam.',
    deutan: 'Đỏ – lục, loại phổ biến nhất: tế bào nón cảm nhận màu lục bị thiếu hoặc yếu, nên khó phân biệt đỏ, lục, nâu và cam.',
    tritan: 'Lam – vàng, hiếm gặp: tế bào nón cảm nhận màu lam bị thiếu hoặc yếu, nên màu lam dễ bị nhầm với lục, màu vàng với hồng hoặc tím.',
    achroma: 'Không thấy màu, rất hiếm gặp: chỉ phân biệt được sáng và tối.',
  },
  severityHint: '100% là mất hẳn sắc giác đó; thấp hơn là dạng nhẹ hơn, cũng là dạng mà phần lớn người có tật này mắc phải.',
  openImage: 'Mở một ảnh…',
  noImage: 'Mở một ảnh để xem người có tật về sắc giác nhìn thấy nó ra sao: một biểu đồ, ảnh chụp màn hình một thiết kế, một bức ảnh.',
  original: 'Ảnh gốc',
  simulatedImage: (condition) => `Ảnh mô phỏng: ${condition}`,
  working: 'Đang mô phỏng…',
  shrunk: (width, height, originalWidth, originalHeight) => `Mô phỏng ở cỡ ${width} × ${height} px; ảnh gốc có cỡ ${originalWidth} × ${originalHeight}.`,
  save: 'Lưu ảnh mô phỏng…',
  failed: 'Không mô phỏng được: nhiều khả năng ứng dụng đã hết bộ nhớ. Hãy thử một ảnh nhỏ hơn.',
  tryAgain: 'Thử lại',
  method: 'Mô phỏng theo mô hình của Machado, Oliveira và Fernandes (2009), trong không gian RGB tuyến tính.',
};

export const zh: typeof en = {
  name: '色盲模拟',
  description: '显示色觉异常的人看到的图片是什么样子。',
  deficiency: '类型',
  deficiencies: {
    protan: '红（protan）',
    deutan: '绿（deutan）',
    tritan: '蓝（tritan）',
    achroma: '无色（achromat）',
  },
  severity: '程度',
  severityOption: (pct) => `${pct}%`,
  names: {
    protan: { full: '红色盲（Protanopia）', partial: '红色弱（Protanomaly）' },
    deutan: { full: '绿色盲（Deuteranopia）', partial: '绿色弱（Deuteranomaly）' },
    tritan: { full: '蓝色盲（Tritanopia）', partial: '蓝色弱（Tritanomaly）' },
    achroma: { full: '全色盲（Achromatopsia）', partial: '全色弱（Achromatomaly）' },
  },
  condition: (name, pct) => (pct === null ? name : `${name}，${pct}%`),
  affects: {
    protan: '红绿色觉异常：感受红光的视锥细胞缺失或减弱，红色看起来更暗，容易与绿色、棕色和橙色混淆。',
    deutan: '红绿色觉异常，最常见的一种：感受绿光的视锥细胞缺失或减弱，红、绿、棕、橙难以区分。',
    tritan: '蓝黄色觉异常，较罕见：感受蓝光的视锥细胞缺失或减弱，蓝色容易与绿色混淆，黄色容易与粉色或紫色混淆。',
    achroma: '完全看不到颜色，非常罕见：只能分辨明暗。',
  },
  severityHint: '100% 表示完全缺失该色觉；更低的值是较轻的类型，大多数色觉异常的人属于这种。',
  openImage: '打开图片…',
  noImage: '打开一张图片，看看色觉异常的人眼中它是什么样子：图表、设计截图、照片都可以。',
  original: '原图',
  simulatedImage: (condition) => `模拟图片：${condition}`,
  working: '正在模拟…',
  shrunk: (width, height, originalWidth, originalHeight) => `按 ${width} × ${height} 像素模拟；原图为 ${originalWidth} × ${originalHeight}。`,
  save: '保存模拟图片…',
  failed: '模拟失败：很可能是应用内存不足。请换一张小一些的图片。',
  tryAgain: '重试',
  method: '采用 Machado、Oliveira 和 Fernandes（2009）的模型，在线性 RGB 中模拟。',
};
