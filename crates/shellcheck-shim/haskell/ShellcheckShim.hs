{-# LANGUAGE ForeignFunctionInterface #-}
{-# LANGUAGE OverloadedStrings #-}
-- | A C interface to the ShellCheck library, for shellcheck-shim.
--
-- Requests and responses are JSON. The response of 'shim_check' has exactly
-- the shape of @shellcheck --format=json1@ (it uses ShellCheck's own JSON1
-- instances and tab handling), or is a string starting with @error: @.
module ShellcheckShim () where

import Control.DeepSeq (force)
import Control.Exception (SomeException, displayException, evaluate, try)
import Data.Aeson
import qualified Data.ByteString as BS
import qualified Data.ByteString.Lazy as BL
import qualified Data.ByteString.Unsafe as BU
import Data.Functor.Identity (runIdentity)
import Data.Word (Word8)
import Foreign.C.String (CString)
import Foreign.Marshal.Alloc (free, mallocBytes)
import Foreign.Marshal.Utils (copyBytes)
import Foreign.Ptr (castPtr)
import Foreign.Storable (pokeByteOff)
import ShellCheck.Checker (checkScript)
import ShellCheck.Data (shellcheckVersion)
import ShellCheck.Formatter.Format (makeNonVirtual)
import ShellCheck.Formatter.JSON1 ()
import ShellCheck.Interface

data File = File String String

instance FromJSON File where
    parseJSON = withObject "File" $ \o -> File <$> o .: "name" <*> o .: "script"

data Request = Request String [Integer] [String] [File]

instance FromJSON Request where
    parseJSON = withObject "Request" $ \o ->
        Request
            <$> o .:? "severity" .!= "style"
            <*> o .:? "exclude" .!= []
            <*> o .:? "enable" .!= []
            <*> o .: "files"

severity :: String -> Severity
severity s = case s of
    "error" -> ErrorC
    "warning" -> WarningC
    "info" -> InfoC
    _ -> StyleC

checkFile :: Request -> File -> [PositionedComment]
checkFile (Request sev excl enable _) (File name script) =
    makeNonVirtual (crComments result) script
  where
    spec = emptyCheckSpec
        { csFilename = name
        , csScript = script
        , csCheckSourced = False
        , csIgnoreRC = True
        , csExcludedWarnings = excl
        , csMinSeverity = severity sev
        , csOptionalChecks = enable
        }
    -- No file system access: `source`d files are not followed.
    result = runIdentity (checkScript (mockedSystemInterface []) spec)

respond :: BS.ByteString -> BL.ByteString
respond input = case eitherDecodeStrict input of
    Left err -> BL.fromStrict (BS.pack (map (fromIntegral . fromEnum) ("error: bad request: " ++ err)))
    Right req@(Request _ _ _ files) ->
        encode (object ["comments" .= concatMap (checkFile req) files])

-- | Copy a ByteString into a NUL-terminated buffer from malloc.
toCString :: BS.ByteString -> IO CString
toCString bs = BU.unsafeUseAsCStringLen bs $ \(src, n) -> do
    dst <- mallocBytes (n + 1)
    copyBytes dst src n
    pokeByteOff dst n (0 :: Word8)
    return dst

shimCheck :: CString -> IO CString
shimCheck p = do
    input <- BS.packCString p
    result <- try (evaluate (force (BL.toStrict (respond input))))
    toCString $ case result of
        Right out -> out
        Left e -> BS.pack (map (fromIntegral . fromEnum) ("error: " ++ displayException (e :: SomeException)))

shimVersion :: IO CString
shimVersion = toCString (BS.pack (map (fromIntegral . fromEnum) shellcheckVersion))

shimFree :: CString -> IO ()
shimFree = free . castPtr

foreign export ccall "shim_check" shimCheck :: CString -> IO CString
foreign export ccall "shim_version" shimVersion :: IO CString
foreign export ccall "shim_free" shimFree :: CString -> IO ()
