import subprocess as sp, json, statistics, re
from pathlib import Path
import tempfile
with tempfile.TemporaryDirectory() as work:
    def file(name):
        return str(Path(work) / (name+'.bae'))
    def cmd(rev,*args):
        return sp.check_output(['./'+rev,*args],text=True)
    for writer,reader in [('after','old'),('old','after')]:
        path=file(writer)
        before=json.loads(cmd(writer,'make',path,'yes'))
        held=sp.Popen(['./'+writer,'read',path],text=True,stdin=sp.PIPE,stdout=sp.PIPE)
        try:
            assert json.loads(held.stdout.readline())==before
            other=file(reader+'-resaved')
            assert json.loads(sp.check_output(['./'+reader,'read',path,other],stdin=sp.DEVNULL,text=True))==before
            assert json.loads(sp.check_output(['./'+writer,'read',other],stdin=sp.DEVNULL,text=True))==before
        finally:
            held.communicate('ok\n')
        assert held.returncode==0
        print('COMPAT simultaneous open and resave',writer,reader,'PASS')
    data={}
    for agent in ['no','yes']:
        sample=file('fixed-'+agent)
        print('fixed file',agent,cmd('before','save',sample,agent))
        for run in range(3):
            for rev in (['before','after'] if run%2==0 else ['after','before']):
                opened=cmd(rev,'open',sample)
                drag=cmd(rev,'drag',file('drag-'+agent+rev+str(run)),agent)
                print(rev,run,agent,opened.strip(),drag.strip())
                for key in ('OPEN us','VmRSS:','VmHWM:','DRAG ns/step','UNDO100 ns','BYTES'):
                    val=float(re.search(key+r'\s+([0-9.]+)',opened+drag).group(1))
                    data.setdefault((agent,rev,key),[]).append(val)
        for key in ('OPEN us','VmRSS:','VmHWM:','DRAG ns/step','UNDO100 ns','BYTES'):
            b,a=[statistics.median(data[agent,r,key]) for r in ['before','after']]
            print(f'MEDIAN {agent} {key} {b} -> {a}   {(a/b-1)*100:+.2f}%')
        print('size after',agent,cmd('after','save',file('new-'+agent),agent))