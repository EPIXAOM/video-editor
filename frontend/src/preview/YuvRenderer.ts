const VERTEX = `#version 300 es
out vec2 uv;
void main() {
  vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  uv = vec2(p.x, 1.0 - p.y);
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

// BT.709 limited range
const FRAGMENT = `#version 300 es
precision highp float;
uniform sampler2D planeY, planeU, planeV;
in vec2 uv;
out vec4 color;
void main() {
  float y = (texture(planeY, uv).r - 16.0 / 255.0) * 255.0 / 219.0;
  float u = (texture(planeU, uv).r - 128.0 / 255.0) * 255.0 / 224.0;
  float v = (texture(planeV, uv).r - 128.0 / 255.0) * 255.0 / 224.0;
  color = vec4(y + 1.5748 * v, y - 0.1873 * u - 0.4681 * v, y + 1.8556 * u, 1.0);
}`;

export class YuvRenderer {
  private readonly gl: WebGL2RenderingContext;
  private readonly planes: { texture: WebGLTexture; width: number; height: number }[];

  constructor(
    canvas: HTMLCanvasElement,
    readonly width: number,
    readonly height: number,
  ) {
    canvas.width = width;
    canvas.height = height;
    const gl = canvas.getContext("webgl2", { alpha: false, antialias: false });
    if (!gl) throw new Error("WebGL2 is not available");
    this.gl = gl;
    // context เดิมของ canvas จำขนาดแรกไว้ เปลี่ยนขนาดภาพแล้วต้องตั้งใหม่ ไม่อย่างนั้นวาดไม่เต็มจอ
    gl.viewport(0, 0, width, height);

    const program = gl.createProgram();
    for (const [type, source] of [
      [gl.VERTEX_SHADER, VERTEX],
      [gl.FRAGMENT_SHADER, FRAGMENT],
    ] as const) {
      const shader = gl.createShader(type);
      if (!shader) throw new Error("cannot create shader");
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      throw new Error(gl.getProgramInfoLog(program) ?? "cannot link shader");
    }
    gl.useProgram(program);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);

    this.planes = ["planeY", "planeU", "planeV"].map((name, unit) => {
      const texture = gl.createTexture();
      const w = unit === 0 ? width : width / 2;
      const h = unit === 0 ? height : height / 2;
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.texStorage2D(gl.TEXTURE_2D, 1, gl.R8, w, h);
      for (const [key, value] of [
        [gl.TEXTURE_MIN_FILTER, gl.LINEAR],
        [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
        [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
        [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
      ] as const) {
        gl.texParameteri(gl.TEXTURE_2D, key, value);
      }
      gl.uniform1i(gl.getUniformLocation(program, name), unit);
      return { texture, width: w, height: h };
    });
  }

  draw(yuv: Uint8Array): void {
    const { gl } = this;
    let offset = 0;
    this.planes.forEach(({ texture, width, height }, unit) => {
      gl.activeTexture(gl.TEXTURE0 + unit);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.texSubImage2D(
        gl.TEXTURE_2D, 0, 0, 0, width, height, gl.RED, gl.UNSIGNED_BYTE,
        yuv.subarray(offset, offset + width * height),
      );
      offset += width * height;
    });
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  /** สีที่วาดจริง ณ พิกัดจากมุมซ้ายบน ต้องเรียกทันทีหลัง draw */
  readPixel(x: number, y: number): [number, number, number] {
    const out = new Uint8Array(4);
    this.gl.readPixels(x, this.height - 1 - y, 1, 1, this.gl.RGBA, this.gl.UNSIGNED_BYTE, out);
    return [out[0] ?? 0, out[1] ?? 0, out[2] ?? 0];
  }
}
