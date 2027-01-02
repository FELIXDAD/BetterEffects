import active_composition as active

def queue(self):
    self.scene()
    self.tap("^Render Queue$")
    self.capture("queue-before")
    self.item("Other")
    self.observe("queue-double", "Other")

active.Walk.queue = queue
active.main()
