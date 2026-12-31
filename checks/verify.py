from pathlib import Path
import re
for mode in ['after']:
 for case in ['stopped','live']:
  rows=(Path('results')/(mode+'-'+case+'.txt')).read_text().splitlines()
  frames={v.split()[1]:v for v in rows if v.startswith('FRAME ')}
  closed=frames['closed']
  mark=next(v for v in rows if v.startswith('MARK closed '))
  budget=next(v for v in rows if v.startswith('BUDGET closed '))
  print(mode,case,closed,mark,budget)
  if mode=='after':
   assert 'nodes=0 ' in mark and 'undo=false' in mark
   assert 'draws=0 ' in closed and 'playing=false' in closed
   assert 'preview=0' in budget and 'gpu=0 ' in budget
   assert 'pics=Some(48)' in frames['small_play']
   assert 'draws=0 ' in frames['small_play']
   assert 'EXIT released' in rows
