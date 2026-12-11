; ISOLATED HARNESS: camera and encoder replies are simulated.
; The harness verifies tracking ID, frame correlation, UID and owner arguments.
M98 Passert(#Examples.Isolated == 1, "Use the isolated command-tour runner")
M98 PpauseCamera
M98 PcaptureCamera
M98 PresumeCamera
M98 PcaptureAndDetect(0)
M98 PupdateTracking(0)
M98 PobjectsInArea(0, #Examples.Available, -100, 100, -100, 100)
M98 Passert(#Examples.Available.Count == 1, "available objects")
#Examples.Owner = "robot0"
M98 PclaimObject(0, #Examples.Target, #Examples.Owner, -100, 100, -100, 100, -1, 5000)
M98 Passert(#Examples.Target.Found == 1, "claim snapshot")
M98 PsetObjectOffset(0, #Examples.Target.UID, #Examples.Owner, 2, -1, 0, 5)
M98 PreleaseObject(0, #Examples.Target.UID, #Examples.Owner)
M98 PclaimObject(0, #Examples.Target, #Examples.Owner, -100, 100, -100, 100, -1, 5000)
; Real production code must confirm pickup using a sensor before completing.
M98 PcompleteObject(0, #Examples.Target.UID, #Examples.Owner)
M98 PclaimObject(0, #Examples.Target, #Examples.Owner, -100, 100, -100, 100, -1, 5000)
M98 PremoveObject(0, #Examples.Target.UID, #Examples.Owner)
; A sensor beside a belt: where the belt was when it saw a carton, then the carton's places.
M98 PwaitSensor(0, #Examples.Seen, 1000)
M98 Passert(#Examples.Seen.Found == 1, "sensor saw a carton")
#Examples.Box = 1 ; a tray of places taught in real programs
M98 PaddCarton(0, #Examples.Seen, #Examples.Box)
#Examples.VisionPassed = 1
