import numpy as np
t = np.arange(96000) / 48000
left = np.sin(2*np.pi*(170*t+810*t**2))*.29
right = np.sin(2*np.pi*330*t)*.16
noise = np.random.default_rng(128).normal(size=len(t))*.08
audio = np.column_stack([left+noise, right-noise])
audio[(t < .08) | (t > .64)] = 0
audio[1200] = [.8,-.4]
audio[21000:24000] *= 1.65
(audio.clip(-1,1)*32767).astype('<i2').tofile('input.pcm')
