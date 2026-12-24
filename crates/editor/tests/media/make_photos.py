# Source pictures for the HEIC and AVIF test photos; see README.md.
import struct, zlib

def png(name, w, h, pixel, icc=None):
    def chunk(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data))
    raw = b''.join(b'\0' + bytes(c for x in range(w) for c in pixel(x, y)) for y in range(h))
    out = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0))
    if icc:
        out += chunk(b'iCCP', b'P3\0\0' + zlib.compress(icc))
    out += chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b'')
    open(name, 'wb').write(out)

def display_p3():
    fixed = lambda v: struct.pack('>i', round(v * 65536))
    xyz = lambda x, y, z: b'XYZ \0\0\0\0' + fixed(x) + fixed(y) + fixed(z)
    # The sRGB curve as a parametric curve of type 3.
    curve = b'para\0\0\0\0' + struct.pack('>HH', 3, 0) + b''.join(map(fixed, (2.4, 1/1.055, 0.055/1.055, 1/12.92, 0.04045)))
    text = 'Test P3'.encode('utf-16-be')
    mluc = b'mluc\0\0\0\0' + struct.pack('>II4sII', 1, 12, b'enUS', len(text), 28) + text
    tags = [(b'desc', mluc), (b'cprt', mluc), (b'wtpt', xyz(0.9642, 1.0, 0.8249)),
            (b'rXYZ', xyz(0.5151, 0.2412, -0.0011)), (b'gXYZ', xyz(0.2920, 0.6922, 0.0419)),
            (b'bXYZ', xyz(0.1571, 0.0666, 0.7841)),
            (b'rTRC', curve), (b'gTRC', curve), (b'bTRC', curve)]
    offset = 128 + 4 + 12 * len(tags)
    table, data = struct.pack('>I', len(tags)), b''
    for name, body in tags:
        body += b'\0' * (-len(body) % 4)
        table += name + struct.pack('>II', offset + len(data), len(body))
        data += body
    size = 128 + len(table) + len(data)
    header = struct.pack('>I4sI4s4s4s', size, b'', 0x04000000, b'mntr', b'RGB ', b'XYZ ')
    header += b'\0' * 12 + b'acsp' + b'\0' * 28 + fixed(0.9642) + fixed(1.0) + fixed(0.8249)
    header += b'\0' * (128 - len(header))
    return header + table + data

RED, GREEN, BLUE, YELLOW = (220, 30, 30), (30, 200, 30), (30, 30, 220), (230, 220, 30)
def quarters(w, h):
    return lambda x, y: ((RED, GREEN) if y < h // 2 else (BLUE, YELLOW))[x >= w // 2]

png('quarters.png', 600, 400, quarters(600, 400))
# The same numbers mean stronger colours in Display P3.
png('p3.png', 600, 400, lambda x, y: (200, 80, 60) if x < 300 else (80, 180, 90), display_p3())
