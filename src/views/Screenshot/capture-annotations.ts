export type Point = { x: number; y: number }
export type AnnotationTool =
  | 'rect'
  | 'ellipse'
  | 'arrow'
  | 'line'
  | 'pen'
  | 'mosaic'
  | 'text'
  | 'number'
  | 'spotlight'

export interface Stroke {
  tool: Exclude<AnnotationTool, 'text'>
  color: string
  width: number
  start: Point
  end: Point
  points: Point[]
  /** 箭头的二次贝塞尔控制点；缺省时为直线 */
  number?: number
  control?: Point
}

interface TextMark {
  tool: 'text'
  point: Point
  color: string
  size: number
  text: string
}

export type Annotation = Stroke | TextMark
export const MOSAIC_BLOCK = 16
export const TEXT_FONT_FAMILY = '"Segoe UI", "Microsoft YaHei UI", "PingFang SC", sans-serif'
export const TEXT_LINE_HEIGHT = 1.25

function drawMosaic(ctx: CanvasRenderingContext2D, mark: Stroke, source: HTMLCanvasElement) {
  const block = MOSAIC_BLOCK
  const radius = Math.max(block * 0.7, mark.width * 4)
  const cells = new Set<number>()

  function brush(point: Point) {
    const x0 = Math.max(0, Math.floor((point.x - radius) / block))
    const x1 = Math.min(source.width - 1, Math.floor((point.x + radius) / block))
    const y0 = Math.max(0, Math.floor((point.y - radius) / block))
    const y1 = Math.min(source.height - 1, Math.floor((point.y + radius) / block))
    for (let y = y0; y <= y1; y++) {
      for (let x = x0; x <= x1; x++) cells.add(y * source.width + x)
    }
  }

  brush(mark.start)
  for (let i = 1; i < mark.points.length; i++) {
    const from = mark.points[i - 1]
    const to = mark.points[i]
    const steps = Math.ceil(Math.hypot(to.x - from.x, to.y - from.y) / block)
    for (let n = 1; n <= steps; n++) {
      brush({
        x: from.x + ((to.x - from.x) * n) / steps,
        y: from.y + ((to.y - from.y) * n) / steps,
      })
    }
  }

  ctx.save()
  ctx.imageSmoothingEnabled = false
  ctx.fillStyle = '#181b21'
  for (const cell of cells) {
    const x = cell % source.width
    const y = Math.floor(cell / source.width)
    ctx.fillRect(x * block, y * block, block, block)
    ctx.drawImage(source, x, y, 1, 1, x * block, y * block, block, block)
  }
  ctx.restore()
}

/** 箭头/直线按控制点采样成折线；其余工具返回各自的路径点 */
export function strokePathPoints(mark: Stroke): Point[] {
  if (mark.control && (mark.tool === 'arrow' || mark.tool === 'line')) {
    const samples: Point[] = []
    const steps = 24
    for (let i = 0; i <= steps; i++) {
      const t = i / steps
      const mt = 1 - t
      samples.push({
        x: mt * mt * mark.start.x + 2 * mt * t * mark.control.x + t * t * mark.end.x,
        y: mt * mt * mark.start.y + 2 * mt * t * mark.control.y + t * t * mark.end.y,
      })
    }
    return samples
  }
  if (mark.tool === 'pen' || mark.tool === 'mosaic') return [mark.start, ...mark.points]
  return [mark.start, mark.end]
}

function distToSegment(point: Point, from: Point, to: Point): number {
  const dx = to.x - from.x
  const dy = to.y - from.y
  const lengthSq = dx * dx + dy * dy
  const t =
    lengthSq === 0
      ? 0
      : Math.min(1, Math.max(0, ((point.x - from.x) * dx + (point.y - from.y) * dy) / lengthSq))
  return Math.hypot(point.x - (from.x + t * dx), point.y - (from.y + t * dy))
}

function distToPath(point: Point, path: Point[]): number {
  let best = Infinity
  for (let i = 1; i < path.length; i++) {
    best = Math.min(best, distToSegment(point, path[i - 1], path[i]))
  }
  return best
}

/** 命中测试：仅在标记描边附近视为命中（形状不填充），tolerance 为帧像素 */
export function hitTestAnnotation(mark: Annotation, point: Point, tolerance: number): boolean {
  if (mark.tool === 'text') return false
  if (mark.tool === 'number')
    return Math.hypot(point.x - mark.start.x, point.y - mark.start.y) <= mark.width * 4
  if (mark.tool === 'rect' || mark.tool === 'spotlight') {
    const left = Math.min(mark.start.x, mark.end.x)
    const right = Math.max(mark.start.x, mark.end.x)
    const top = Math.min(mark.start.y, mark.end.y)
    const bottom = Math.max(mark.start.y, mark.end.y)
    const corners: [Point, Point][] = [
      [
        { x: left, y: top },
        { x: right, y: top },
      ],
      [
        { x: right, y: top },
        { x: right, y: bottom },
      ],
      [
        { x: right, y: bottom },
        { x: left, y: bottom },
      ],
      [
        { x: left, y: bottom },
        { x: left, y: top },
      ],
    ]
    return corners.some(([from, to]) => distToSegment(point, from, to) <= tolerance)
  }
  if (mark.tool === 'ellipse') {
    const [start, end] = [mark.start, mark.end]
    const cx = start.x + (end.x - start.x) / 2
    const cy = start.y + (end.y - start.y) / 2
    const rx = Math.abs((end.x - start.x) / 2)
    const ry = Math.abs((end.y - start.y) / 2)
    if (rx === 0 || ry === 0) return false
    const samples: Point[] = []
    for (let i = 0; i < 36; i++) {
      const angle = (i / 36) * Math.PI * 2
      samples.push({ x: cx + rx * Math.cos(angle), y: cy + ry * Math.sin(angle) })
    }
    return distToPath(point, samples) <= tolerance
  }
  return distToPath(point, strokePathPoints(mark)) <= tolerance
}

export function cloneAnnotation(mark: Stroke): Stroke
export function cloneAnnotation(mark: TextMark): TextMark
export function cloneAnnotation(mark: Annotation): Annotation
export function cloneAnnotation(mark: Annotation): Annotation {
  if (mark.tool === 'text') return { ...mark, point: { ...mark.point } }
  return {
    ...mark,
    start: { ...mark.start },
    end: { ...mark.end },
    points: mark.points.map(point => ({ ...point })),
    control: mark.control ? { ...mark.control } : undefined,
  }
}

export function translateAnnotation(mark: Annotation, dx: number, dy: number): Annotation {
  const clone = cloneAnnotation(mark)
  if (clone.tool === 'text') {
    clone.point.x += dx
    clone.point.y += dy
    return clone
  }
  clone.start.x += dx
  clone.start.y += dy
  clone.end.x += dx
  clone.end.y += dy
  if (clone.control) {
    clone.control.x += dx
    clone.control.y += dy
  }
  for (const point of clone.points) {
    point.x += dx
    point.y += dy
  }
  return clone
}

/** 选中态描边：虚线沿标记轮廓一圈，导出时不绘制 */
export function drawSelectionOutline(ctx: CanvasRenderingContext2D, mark: Annotation) {
  ctx.save()
  ctx.setLineDash([5, 4])
  ctx.lineWidth = 1.5
  ctx.strokeStyle = 'rgba(96, 132, 255, 0.95)'
  ctx.beginPath()
  if (mark.tool === 'text') {
    ctx.font = `600 ${mark.size}px ${TEXT_FONT_FAMILY}`
    let width = 0
    const lines = mark.text.split('\n')
    for (const line of lines) width = Math.max(width, ctx.measureText(line).width)
    ctx.rect(
      mark.point.x - 3,
      mark.point.y - 3,
      width + 6,
      lines.length * mark.size * TEXT_LINE_HEIGHT + 6
    )
  } else if (mark.tool === 'number') {
    ctx.arc(mark.start.x, mark.start.y, mark.width * 4 + 3, 0, Math.PI * 2)
  } else if (mark.tool === 'rect' || mark.tool === 'spotlight') {
    const dx = mark.end.x - mark.start.x
    const dy = mark.end.y - mark.start.y
    ctx.rect(mark.start.x, mark.start.y, dx, dy)
  } else if (mark.tool === 'ellipse') {
    const dx = mark.end.x - mark.start.x
    const dy = mark.end.y - mark.start.y
    ctx.ellipse(
      mark.start.x + dx / 2,
      mark.start.y + dy / 2,
      Math.abs(dx / 2),
      Math.abs(dy / 2),
      0,
      0,
      Math.PI * 2
    )
  } else {
    const path = strokePathPoints(mark)
    ctx.moveTo(path[0].x, path[0].y)
    for (let i = 1; i < path.length; i++) ctx.lineTo(path[i].x, path[i].y)
  }
  ctx.stroke()
  ctx.restore()
}

/** 直线/箭头主体与箭头头部；带控制点时走二次贝塞尔，方向跟随末端切线 */
function drawArrowOrLine(ctx: CanvasRenderingContext2D, mark: Stroke) {
  const { start, end } = mark
  const dx = end.x - start.x
  const dy = end.y - start.y
  ctx.moveTo(start.x, start.y)
  if (mark.tool === 'arrow' && mark.control) {
    ctx.quadraticCurveTo(mark.control.x, mark.control.y, end.x, end.y)
  } else {
    ctx.lineTo(end.x, end.y)
  }
  if (mark.tool !== 'arrow') return
  const angle = mark.control
    ? Math.atan2(end.y - mark.control.y, end.x - mark.control.x)
    : Math.atan2(dy, dx)
  const tip = Math.min(Math.hypot(dx, dy) * 0.45, mark.width * 4)
  for (const offset of [-Math.PI / 6, Math.PI / 6]) {
    ctx.moveTo(end.x, end.y)
    ctx.lineTo(end.x - tip * Math.cos(angle + offset), end.y - tip * Math.sin(angle + offset))
  }
}

/** 手绘笔迹自成路径并完成描边；单点时画成圆点 */
function drawPen(ctx: CanvasRenderingContext2D, mark: Stroke) {
  ctx.beginPath()
  if (mark.points.length === 1) {
    ctx.arc(mark.start.x, mark.start.y, mark.width / 2, 0, Math.PI * 2)
    ctx.fill()
    return
  }
  ctx.moveTo(mark.start.x, mark.start.y)
  for (const point of mark.points) ctx.lineTo(point.x, point.y)
  ctx.stroke()
}

export function drawAnnotations(
  ctx: CanvasRenderingContext2D,
  annotations: Annotation[],
  mosaicSource: HTMLCanvasElement | undefined
) {
  // Clip once per aperture so overlapping highlights stay bright.
  if (annotations.some(mark => mark.tool === 'spotlight')) {
    ctx.save()
    const { e, f } = ctx.getTransform()
    const x = -e,
      y = -f
    for (const mark of annotations) {
      if (mark.tool !== 'spotlight') continue
      ctx.beginPath()
      ctx.rect(x, y, ctx.canvas.width, ctx.canvas.height)
      ctx.rect(mark.start.x, mark.start.y, mark.end.x - mark.start.x, mark.end.y - mark.start.y)
      ctx.clip('evenodd')
    }
    ctx.fillStyle = 'rgba(0,0,0,.55)'
    ctx.fillRect(x, y, ctx.canvas.width, ctx.canvas.height)
    ctx.restore()
  }
  ctx.lineCap = 'round'
  ctx.lineJoin = 'round'
  ctx.textBaseline = 'top'
  for (const mark of annotations) {
    if (mark.tool === 'mosaic') {
      if (mosaicSource) drawMosaic(ctx, mark, mosaicSource)
      continue
    }
    ctx.fillStyle = mark.color
    if (mark.tool === 'text') {
      ctx.font = `600 ${mark.size}px ${TEXT_FONT_FAMILY}`
      mark.text.split('\n').forEach((line, index) => {
        ctx.fillText(line, mark.point.x, mark.point.y + index * mark.size * TEXT_LINE_HEIGHT)
      })
      continue
    }
    ctx.strokeStyle = mark.color
    ctx.lineWidth = mark.width
    const { start, end } = mark
    const dx = end.x - start.x
    const dy = end.y - start.y
    ctx.beginPath()
    switch (mark.tool) {
      case 'number':
        ctx.save()
        ctx.arc(start.x, start.y, mark.width * 4, 0, Math.PI * 2)
        ctx.fill()
        ctx.strokeStyle = '#fff'
        ctx.lineWidth = 1.5
        ctx.stroke()
        ctx.fillStyle = ['#ffffff', '#ffba27', '#34d399', '#38bdf8'].includes(mark.color)
          ? '#17191f'
          : '#fff'
        ctx.font = 'bold ' + mark.width * 4.5 + 'px sans-serif'
        ctx.textBaseline = 'middle'
        ctx.textAlign = 'center'
        ctx.fillText(String(mark.number), start.x, start.y, mark.width * 7)
        ctx.restore()
        continue
      case 'spotlight':
        continue
      case 'rect':
        ctx.rect(start.x, start.y, dx, dy)
        break
      case 'ellipse':
        ctx.ellipse(
          start.x + dx / 2,
          start.y + dy / 2,
          Math.abs(dx / 2),
          Math.abs(dy / 2),
          0,
          0,
          Math.PI * 2
        )
        break
      case 'pen':
        drawPen(ctx, mark)
        continue
      case 'arrow':
      case 'line':
        drawArrowOrLine(ctx, mark)
        break
    }
    ctx.stroke()
  }
}
